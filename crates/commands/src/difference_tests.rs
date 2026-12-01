//! Every figure against one that was computed separately, from the definitions, in another language and by another way: colour matrices by
//! Cramer's rule, hues as arguments of complex numbers, SSIM as centred sums over each 11 × 11 window, the earth mover's distance as the mean
//! difference of the two samples in order. (Plain Python; the pictures are the formula of `pictures`.)
use super::*;

const W: u32 = 47;
const H: u32 = 33;
/// Uneven sides, a pattern without regularity, and values below 0 and above 1.
fn pictures(a: &str, b: &str) -> (Image, Image) {
    let of = |f: &dyn Fn(f64, f64, f64, f64) -> [f64; 3], space: &str| {
        let px = (0..H).flat_map(|y| (0..W).map(move |x| (x as u64, y as u64)));
        let px = px.map(|(x, y)| {
            let (r, g, b) =
                (((x * 7 + y * 13) % 101) as f64 / 100.0, ((x * x + 3 * y) % 97) as f64 / 96.0, ((5 * x + y * y) % 89) as f64 / 88.0);
            let c = f(r, g, b, x as f64).map(|v| v as f32);
            [c[0], c[1], c[2], 1.0]
        });
        Image { w: W, h: H, px: px.collect(), color_space: space.into() }
    };
    let (mut a, mut b) = (of(&|r, g, b, _| [r, g, b], a), of(&|r, g, b, x| [r * 1.2 - 0.1, g * 0.9 + 0.03 * x / W as f64, b * b], b));
    shown(&mut a);
    shown(&mut b);
    (a, b)
}
struct Reference {
    a: &'static str,
    b: &'static str,
    mean: f64,
    max: f64,
    zones: [f64; 9],
    psnr: f64,
    ssim: f64,
    histogram: [f64; 4],
}
#[rustfmt::skip]
const REFERENCES: [Reference; 7] = [
    Reference { a: "rec709", b: "rec709", mean: 10.050140741633554, max: 31.562629127714295, zones: [10.29416839204596, 9.384851122368632, 10.471455657886796, 10.72996942813716, 9.940911808443538, 9.911707018977275, 9.86839116061124, 9.92727850497328, 9.932885183472864], psnr: 19.010891083763862, ssim: 0.9907205274519155, histogram: [0.03726098572295615, 0.041311599806639426, 0.037554682029630554, 0.16548085207222912] },
    Reference { a: "srgb", b: "rec709", mean: 10.911193576901931, max: 31.229403425786035, zones: [11.496779014104673, 10.284206445727019, 11.081341177184472, 11.639800792347806, 10.82215272400424, 10.729465934167553, 10.689258701159922, 10.772654334689, 10.66923703202463], psnr: 19.010891083763862, ssim: 0.9907205274519155, histogram: [0.03726098572295615, 0.041311599806639426, 0.037554682029630554, 0.16548085207222912] },
    Reference { a: "display-p3", b: "display-p3", mean: 10.851812161819394, max: 31.819615513755014, zones: [11.44164236857175, 10.32058244359428, 11.219827098069466, 11.338849464795926, 10.700866912491536, 10.74627434698428, 10.449977296700398, 10.708120498911525, 10.750224625312116], psnr: 19.010891083763862, ssim: 0.9907205274519155, histogram: [0.03726098572295615, 0.041311599806639426, 0.037554682029630554, 0.16548085207222912] },
    Reference { a: "linear-rec709", b: "linear-rec709", mean: 9.688360757421677, max: 51.41270641442992, zones: [11.235308148315102, 9.343808399453977, 10.158405190385148, 9.454894817788407, 9.849268410320498, 9.610544238260456, 8.975511451672308, 9.171562269121306, 9.402597961335118], psnr: 18.884569015632763, ssim: 0.9900580483868594, histogram: [0.037257834475030456, 0.041311599806639426, 0.037554682029630554, 0.16548085207222912] },
    Reference { a: "acescg", b: "acescg", mean: 11.584030512466926, max: 70.56687119657256, zones: [12.992237435139328, 11.234014184333946, 11.96788834346647, 11.39101873637925, 11.942711418484548, 11.443537151116251, 11.120108425604343, 10.923144023589485, 11.235011484173423], psnr: 18.884569015632763, ssim: 0.9900580483868594, histogram: [0.037257834475030456, 0.041311599806639426, 0.037554682029630554, 0.16548085207222912] },
    Reference { a: "pq", b: "pq", mean: 20.637597860594816, max: 125.76136485811983, zones: [19.63102767384016, 19.560695652858914, 19.636954761898735, 22.116408651719738, 20.40953472780272, 19.959070202198728, 22.36586333091044, 21.47729251345188, 20.465850871537697], psnr: 19.010891083763862, ssim: 0.9910331854542497, histogram: [0.03380406674847306, 0.041311599806639426, 0.037554682029630554, 0.16548085207222912] },
    Reference { a: "hlg", b: "hlg", mean: 14.142209209084626, max: 60.301336725500356, zones: [14.161495229109478, 13.350520257666405, 13.91102554815617, 14.998119324953622, 13.928819927185298, 13.67325593235529, 14.82688971934461, 14.317552340950956, 14.063528499059634], psnr: 19.010891083763862, ssim: 0.9910331854542497, histogram: [0.03380406674847306, 0.041311599806639426, 0.037554682029630554, 0.16548085207222912] },
];
#[track_caller]
fn near(what: &str, got: f64, want: f64, by: f64) {
    assert!((got - want).abs() <= by * want.abs(), "{what}: {got} is not {want}")
}
#[test]
fn every_figure_is_that_of_the_reference() {
    for r in &REFERENCES {
        let (a, b) = pictures(r.a, r.b);
        comparable(&a, &b).unwrap();
        let d = delta_e(&a, &b);
        let say = |w: &str| format!("{} against {}: {w}", r.a, r.b);
        near(&say("mean"), d.mean, r.mean, 1e-9);
        near(&say("max"), d.max, r.max, 1e-9);
        for (k, w) in r.zones.iter().enumerate() {
            near(&say(&format!("zone {k}")), d.zones[k / 3][k % 3], *w, 1e-9)
        }
        near(&say("psnr"), psnr(&a, &b).unwrap(), r.psnr, 1e-12);
        near(&say("ssim"), ssim(&a, &b).unwrap(), r.ssim, 1e-12);
        for (k, (g, w)) in histogram_distance(&a, &b).iter().zip(&r.histogram).enumerate() {
            near(&say(&format!("histogram {k}")), *g, *w, 1e-12)
        }
    }
    // (x, y) and the mean of the difference image
    let (a, b) = pictures("rec709", "rec709");
    let d = image(&a, &b);
    for ((x, y), want) in [
        ((0, 0), [0.5, 0.5, 0.5]),
        ((9, 5), [0.31599998474121094, 0.12297868728637695, 0.0]),
        ((23, 16), [0.6279997825622559, 0.17539024353027344, 0.0]),
        ((40, 20), [0.3799999952316284, 0.5562942922115326, 0.0]),
        ((46, 32), [0.34800004959106445, 0.2924468517303467, 0.1694214753806591f64]),
    ] {
        let p = d.px[(y * W + x) as usize];
        assert!((0..3).all(|c| (p[c] as f64 - want[c]).abs() < 1e-6) && p[3] == 1.0, "{x} {y}: {p:?}");
    }
    for (c, want) in [0.49904062104400015, 0.35881474326250007, 0.07365082803025132].iter().enumerate() {
        let m = d.px.iter().map(|p| p[c] as f64).sum::<f64>() / d.px.len() as f64;
        near("mean of the difference image", m, *want, 1e-6)
    }
    assert_eq!(d.color_space, "srgb");
}
/// What is beyond the code range is not seen: the same picture with and without it is the same. Linear light goes on.
#[test]
fn what_is_beyond_the_codes_is_not_seen() {
    let i = |v: f32, id: &str| Image { w: 12, h: 12, px: vec![[v, 0.5, 1.0 - v, 1.0]; 144], color_space: id.into() };
    for (id, same) in [
        ("rec709", true),
        ("rec709-g24", true),
        ("display-p3", true),
        ("pq", true),
        ("hlg", true),
        ("nothing known", true),
        ("acescg", false),
        ("slog3-sgamut3cine", false),
    ] {
        let (mut a, mut b) = (i(1.4, id), i(1.0, id));
        shown(&mut a);
        shown(&mut b);
        assert_eq!(psnr(&a, &b).is_none(), same, "{id}");
        assert_eq!(delta_e(&a, &b).max == 0.0, same, "{id}");
    }
    for v in [f32::NAN, f32::INFINITY] {
        let mut a = i(v, "rec709");
        shown(&mut a);
        assert!(comparable(&a, &a).is_err(), "{v} does not become a number");
    }
}
/// The pairs that Sharma, Wu and Dalal published with their paper, to the digits printed there.
#[test]
#[rustfmt::skip]
fn ciede2000_of_the_published_pairs() {
    for (k, v) in [
        [50.0, 2.6772, -79.7751, 50.0, 0.0, -82.7485, 2.0425], [50.0, 3.1571, -77.2803, 50.0, 0.0, -82.7485, 2.8615],
        [50.0, 2.8361, -74.0200, 50.0, 0.0, -82.7485, 3.4412], [50.0, -1.3802, -84.2814, 50.0, 0.0, -82.7485, 1.0000],
        [50.0, -1.1848, -84.8006, 50.0, 0.0, -82.7485, 1.0000], [50.0, -0.9009, -85.5211, 50.0, 0.0, -82.7485, 1.0000],
        [50.0, 0.0, 0.0, 50.0, -1.0, 2.0, 2.3669], [50.0, -1.0, 2.0, 50.0, 0.0, 0.0, 2.3669],
        [50.0, 2.4900, -0.0010, 50.0, -2.4900, 0.0009, 7.1792], [50.0, 2.4900, -0.0010, 50.0, -2.4900, 0.0010, 7.1792],
        [50.0, 2.4900, -0.0010, 50.0, -2.4900, 0.0011, 7.2195], [50.0, 2.4900, -0.0010, 50.0, -2.4900, 0.0012, 7.2195],
        [50.0, -0.0010, 2.4900, 50.0, 0.0009, -2.4900, 4.8045], [50.0, -0.0010, 2.4900, 50.0, 0.0010, -2.4900, 4.8045],
        [50.0, -0.0010, 2.4900, 50.0, 0.0011, -2.4900, 4.7461], [50.0, 2.5, 0.0, 50.0, 0.0, -2.5, 4.3065],
        [50.0, 2.5, 0.0, 73.0, 25.0, -18.0, 27.1492], [50.0, 2.5, 0.0, 61.0, -5.0, 29.0, 22.8977],
        [50.0, 2.5, 0.0, 56.0, -27.0, -3.0, 31.9030], [50.0, 2.5, 0.0, 58.0, 24.0, 15.0, 19.4535],
        [50.0, 2.5, 0.0, 50.0, 3.1736, 0.5854, 1.0000], [50.0, 2.5, 0.0, 50.0, 3.2972, 0.0, 1.0000],
        [50.0, 2.5, 0.0, 50.0, 1.8634, 0.5757, 1.0000], [50.0, 2.5, 0.0, 50.0, 3.2592, 0.3350, 1.0000],
        [60.2574, -34.0099, 36.2677, 60.4626, -34.1751, 39.4387, 1.2644], [63.0109, -31.0961, -5.8663, 62.8187, -29.7946, -4.0864, 1.2630],
        [61.2901, 3.7196, -5.3901, 61.4292, 2.2480, -4.9620, 1.8731], [35.0831, -44.1164, 3.7933, 35.0232, -40.0716, 1.5901, 1.8645],
        [22.7233, 20.0904, -46.6940, 23.0331, 14.9730, -42.5619, 2.0373], [36.4612, 47.8580, 18.3852, 36.2715, 50.5065, 21.2231, 1.4146],
        [90.8027, -2.0831, 1.4410, 91.1528, -1.6435, 0.0447, 1.4441], [90.9257, -0.5406, -0.9208, 88.6381, -0.8985, -0.7239, 1.5381],
        [6.7747, -0.2908, -2.4247, 5.8714, -0.0985, -2.2286, 0.6377], [2.0776, 0.0795, -1.1350, 0.9033, -0.0636, -0.5514, 0.9082],
    ].iter().enumerate() {
        let (a, b) = ([v[0], v[1], v[2]], [v[3], v[4], v[5]]);
        assert!((de2000(a, b) - v[6]).abs() < 5.01e-5 && (de2000(b, a) - v[6]).abs() < 5.01e-5, "pair {}: {} and {}, not {}", k + 1, de2000(a, b), de2000(b, a), v[6]);
    }
}
#[test]
fn what_is_the_same_is_no_distance_apart() {
    let (a, b) = pictures("rec709", "rec709");
    assert_eq!((delta_e(&a, &a), psnr(&a, &a), histogram_distance(&a, &a)), (DeltaE::default(), None, [0.0; 4]));
    assert!((ssim(&a, &a).unwrap() - 1.0).abs() < 1e-12);
    assert!(image(&a, &a).px.iter().all(|p| *p == [0.5, 0.5, 0.5, 1.0]));
    // either way round
    let (d, e) = (delta_e(&a, &b), delta_e(&b, &a));
    assert!((d.mean - e.mean).abs() < 1e-9 && (d.max - e.max).abs() < 1e-9);
    assert_eq!(histogram_distance(&a, &b), histogram_distance(&b, &a));
    // the same light in another space: code values differ, colours do not
    let grey = |id: &str, v: f64| Image { w: 16, h: 16, px: vec![[v as f32, v as f32, v as f32, 1.0]; 256], color_space: id.into() };
    let light = 0.2;
    let of = |id: &str| grey(id, pc::space(id).tf.encode(light));
    for id in ["srgb", "rec709-g22", "display-p3", "linear-rec709", "pq"] {
        let d = delta_e(&of("rec709"), &of(id));
        assert!(d.max < 2e-3, "{id}: {d:?}");
    }
    // and the same codes in another space are other colours
    for id in ["srgb", "rec709-g22", "linear-rec709", "pq"] {
        assert!(delta_e(&grey("rec709", 0.5), &grey(id, 0.5)).mean > 0.5, "{id}");
    }
}
#[test]
fn tones_that_move_count_by_how_far_they_move() {
    let flat = |v: f32| Image { w: 20, h: 11, px: vec![[v, v, v, 1.0]; 220], color_space: "rec709".into() };
    for (a, b, want) in [(0.0, 1.0, 1.0), (0.2, 0.3, 0.1), (0.5, 0.5, 0.0), (-3.0, 7.0, 1.0)] {
        // to a code
        assert!(histogram_distance(&flat(a), &flat(b)).iter().all(|d| (d - want).abs() < 1.0 / 1023.0), "{a} {b}");
    }
    // where they are plays no part
    let mut a = flat(0.0);
    a.px[..110].fill([1.0; 4]);
    let mut b = a.clone();
    b.px.reverse();
    assert!(histogram_distance(&a, &b) == [0.0; 4] && psnr(&a, &b).unwrap() < 1.0 && ssim(&a, &b).unwrap() < 0.1);
    // half of the picture moves by 0.4: 0.2 on average, whatever is between
    let mut c = flat(0.1);
    c.px[..110].fill([0.5; 4]);
    assert!(histogram_distance(&flat(0.1), &c).iter().all(|d| (d - 0.2).abs() < 1.0 / 1023.0));
}
#[test]
fn what_has_no_distance_is_refused() {
    let i = |w: u32, h: u32| Image { w, h, px: vec![[0.5; 4]; (w * h) as usize], color_space: "rec709".into() };
    assert!(comparable(&i(4, 4), &i(4, 5)).unwrap_err().to_string().contains("4x4 vs 4x5"));
    for v in [f32::NAN, f32::INFINITY] {
        let mut a = i(16, 16);
        a.px[7][1] = v;
        for (x, y, who) in [(&a, &i(16, 16), "a has 1"), (&i(16, 16), &a, "b has 1")] {
            assert!(comparable(x, y).unwrap_err().to_string().contains(who));
        }
    }
    // an infinite alpha is no colour
    let mut a = i(16, 16);
    a.px[0][3] = f32::NAN;
    assert!(comparable(&a, &i(16, 16)).is_ok());
    // no window fits: no figure rather than a wrong one
    assert!(ssim(&i(10, 40), &i(10, 40)).is_none() && ssim(&i(40, 10), &i(40, 10)).is_none() && ssim(&i(11, 11), &i(11, 11)).is_some());
    // pictures that are smaller than a ninth each
    let d = delta_e(&i(2, 1), &i(2, 1));
    assert!(d.zones.iter().flatten().all(|z| *z == 0.0));
}
