//! Lottie animations (title-lottie): frames against the exact share of every pixel that a shape covers, worked out here from the format's own words (easing curves, moves
//! along curves, arcs, stars, mattes) and not by what draws them; their texts and colours with others in their place; archives; files of strangers.
mod common;
use pn_base::{zip, *};
use pn_media::*;
use pn_model::{Decode, decode::Over};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const W: usize = 200;
const H: usize = 200;
fn folder(name: &str) -> PathBuf {
    common::home();
    let d = common::dir().join("out").join(format!("{}-lottie-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn file(d: &Path, n: &str, b: &[u8]) -> PathBuf {
    let f = d.join(n);
    std::fs::write(&f, b).unwrap();
    f
}
fn anim(layers: &str, more: &str) -> String {
    format!(r#"{{"v":"5.7.0","fr":30,"ip":0,"op":60,"w":{W},"h":{H},"assets":[],"layers":[{layers}]{more}}}"#).replace(r#""assets":[],"#, if more.contains("\"assets\"") { "" } else { r#""assets":[],"# })
}
fn layer(ty: i32, ind: i32, ks: &str, more: &str) -> String {
    format!(r#"{{"ty":{ty},"nm":"L{ind}","ind":{ind},"ip":0,"op":60,"st":0,"ks":{{{ks}}}{more}}}"#)
}
fn shapes(ind: i32, ks: &str, items: &str) -> String {
    layer(4, ind, ks, &format!(r#","shapes":[{items}]"#))
}
fn gr(items: &str, t: &str) -> String {
    format!(r#"{{"ty":"gr","nm":"G","it":[{items},{{"ty":"tr"{t}}}]}}"#)
}
fn fl(c: [f64; 3], o: f64) -> String {
    format!(r#"{{"ty":"fl","nm":"Fill","c":{{"a":0,"k":[{},{},{}]}},"o":{{"k":{o}}},"r":1}}"#, c[0], c[1], c[2])
}
fn st(c: [f64; 3], w: f64, cap: i32) -> String {
    format!(r#"{{"ty":"st","nm":"Line","c":{{"a":0,"k":[{},{},{}]}},"o":{{"k":100}},"w":{{"k":{w}}},"lc":{cap},"lj":1,"ml":10}}"#, c[0], c[1], c[2])
}
fn el(x: f64, y: f64, w: f64, h: f64) -> String {
    format!(r#"{{"ty":"el","p":{{"k":[{x},{y}]}},"s":{{"k":[{w},{h}]}}}}"#)
}
fn rc(x: f64, y: f64, w: f64, h: f64, r: f64) -> String {
    format!(r#"{{"ty":"rc","p":{{"k":[{x},{y}]}},"s":{{"k":[{w},{h}]}},"r":{{"k":{r}}}}}"#)
}
/// Straight, 0..1.
fn decoded(f: &Path, n: i64, long: u16, over: &[(&str, &str)]) -> (usize, usize, Vec<[f64; 4]>) {
    let m: BTreeMap<String, String> = over.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let o = OpenOptions { downscale: 0, decode: Decode { long_side: long, over: Over::of(&m), ..Default::default() }, ..Default::default() };
    let s = open_video(f, 0, o).unwrap_or_else(|e| panic!("{e:#}"));
    let v = s.get(n).unwrap();
    let (w, h) = (v.pb.width() as usize, v.pb.height() as usize);
    let px = v.pb.map_read(0, |d, row| (0..w * h).map(|i| { let o = i / w * row + i % w * 8; std::array::from_fn(|c| u16::from_le_bytes([d[o + c * 2], d[o + c * 2 + 1]]) as f64 / 65535.0) }).collect()).unwrap();
    (w, h, px)
}

// ------------------------------------------------------------------ what it should be
type P = [f64; 2];
/// What covers a point of the picture (straight colour), over what is below it.
type Paint<'a> = dyn Fn(P) -> [f64; 4] + 'a;
fn over(top: [f64; 4], below: [f64; 4]) -> [f64; 4] {
    let a = top[3] + below[3] * (1.0 - top[3]);
    if a <= 0.0 {
        return [0.0; 4];
    }
    std::array::from_fn(|i| if i == 3 { a } else { (top[i] * top[3] + below[i] * below[3] * (1.0 - top[3])) / a })
}
fn on(yes: bool, c: [f64; 3], a: f64) -> [f64; 4] {
    if yes { [c[0], c[1], c[2], a] } else { [0.0; 4] }
}
/// The mean of 32 x 32 points of every pixel, premultiplied as a picture is (of one point, where it is the same all over the pixel and at its edges).
fn exact(w: usize, h: usize, k: f64, f: &Paint) -> Vec<[f64; 4]> {
    const N: usize = 32;
    const LOOK: usize = 8;
    (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f64, (i / w) as f64);
            let at = |u: f64, v: f64| f([(x + u) / k, (y + v) / k]);
            let first = at(0.5, 0.5);
            if (0..(LOOK + 1) * (LOOK + 1)).all(|j| at((j % (LOOK + 1)) as f64 / LOOK as f64, (j / (LOOK + 1)) as f64 / LOOK as f64) == first) {
                return [first[0] * first[3], first[1] * first[3], first[2] * first[3], first[3]];
            }
            let mut s = [0.0; 4];
            for j in 0..N * N {
                let c = at(((j % N) as f64 + 0.5) / N as f64, ((j / N) as f64 + 0.5) / N as f64);
                (0..3).for_each(|i| s[i] += c[i] * c[3]);
                s[3] += c[3]
            }
            s.map(|v| v / (N * N) as f64)
        })
        .collect()
}
fn lab(c: [f64; 3]) -> [f64; 3] {
    let l = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    let x = (0.4124 * l[0] + 0.3576 * l[1] + 0.1805 * l[2]) / 0.95047;
    let y = 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2];
    let z = (0.0193 * l[0] + 0.1192 * l[1] + 0.9505 * l[2]) / 1.08883;
    let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    [116.0 * f(y) - 16.0, 500.0 * (f(x) - f(y)), 200.0 * (f(y) - f(z))]
}
/// The distances of two pictures over a ground.
fn distances(got: &[[f64; 4]], want: &[[f64; 4]], ground: f64) -> Vec<f64> {
    got.iter()
        .zip(want)
        .map(|(g, w)| {
            let a = lab(std::array::from_fn(|i| g[i] * g[3] + ground * (1.0 - g[3])));
            let b = lab(std::array::from_fn(|i| w[i] + ground * (1.0 - w[3])));
            (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
        })
        .collect()
}
#[track_caller]
fn same(what: &str, f: &Path, n: i64, paint: &Paint) {
    // (at twice its size one frame of the list is looked at)
    for (long, k) in [(0u16, 1.0), (2 * W as u16, 2.0)].into_iter().filter(|x| x.0 == 0 || n == 0 || n == 24) {
        let (w, h, got) = decoded(f, n, long, &[]);
        assert_eq!((w, h), ((W as f64 * k) as usize, (H as f64 * k) as usize));
        let want = exact(w, h, k, paint);
        let seen = want.iter().filter(|c| c[3] > 0.02).count();
        assert!(seen > w * h / 100, "{what}: nothing is to be seen at {n}");
        for ground in [0.0, 1.0, 0.5] {
            let mut d = distances(&got, &want, ground);
            let mean = d.iter().sum::<f64>() / d.len() as f64;
            let far = d.iter().position(|x| *x > 12.0).map(|i| ([i % w, i / w], got[i], want[i]));
            d.sort_by(f64::total_cmp);
            let most = d[d.len() * 99 / 100];
            if !(most <= 2.0 && mean <= 0.1 && d[d.len() - 1] <= 12.0) {
                let o = common::dir().join("out").join(format!("lottie-{}.ppm", what.replace(' ', "-")));
                let mut b = format!("P6 {} {h} 255\n", w * 2).into_bytes();
                for y in 0..h {
                    for p in [&got, &want] {
                        let premul = std::ptr::eq(p, &got);
                        for x in 0..w {
                            let c = p[y * w + x];
                            (0..3).for_each(|i| b.push(((if premul { c[i] * c[3] } else { c[i] }) * 255.0 + 127.0 * (1.0 - c[3])).clamp(0.0, 255.0) as u8))
                        }
                    }
                }
                let _ = std::fs::write(&o, b);
                panic!("{what}, frame {n}, x{k}, over {ground}: 99 % within {most:.2}, mean {mean:.3}, farthest {:.2} {far:?}; {}", d[d.len() - 1], o.display())
            }
        }
    }
}
/// Into the space of something that is placed, turned (clockwise) and scaled.
fn back(p: P, at: P, deg: f64, s: P) -> P {
    let (x, y) = (p[0] - at[0], p[1] - at[1]);
    let (sn, c) = deg.to_radians().sin_cos();
    [(c * x + sn * y) / s[0], (-sn * x + c * y) / s[1]]
}
fn ellipse(p: P, w: f64, h: f64) -> bool {
    (p[0] / (w / 2.0)).powi(2) + (p[1] / (h / 2.0)).powi(2) <= 1.0
}
fn boxed(p: P, w: f64, h: f64, r: f64) -> bool {
    let (x, y) = (p[0].abs(), p[1].abs());
    if x > w / 2.0 || y > h / 2.0 {
        return false;
    }
    let (dx, dy) = (x - (w / 2.0 - r), y - (h / 2.0 - r));
    !(dx > 0.0 && dy > 0.0 && dx.hypot(dy) > r)
}
fn polygon(p: P, v: &[P]) -> bool {
    let mut odd = false;
    for i in 0..v.len() {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            odd = !odd
        }
    }
    odd
}
/// The easing curve (0,0) (a,b) (c,d) (1,1), by halving.
fn ease(a: f64, b: f64, c: f64, d: f64, x: f64) -> f64 {
    let f = |p: f64, q: f64, t: f64| 3.0 * p * t * (1.0 - t) * (1.0 - t) + 3.0 * q * t * t * (1.0 - t) + t * t * t;
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let m = (lo + hi) / 2.0;
        if f(a, c, m) < x { lo = m } else { hi = m }
    }
    f(b, d, lo)
}
const FRAMES: [i64; 7] = [0, 7, 15, 24, 31, 45, 58];

#[test]
fn shapes_and_styles() {
    let d = folder("shapes");
    let (red, blue, green) = ([0.9, 0.2, 0.1], [0.1, 0.1, 0.5], [0.2, 0.7, 0.3]);
    let star: Vec<P> = (0..10).map(|i| {
        let (r, a) = (if i % 2 == 0 { 34.0 } else { 15.0 }, (-90.0 + 10.0 + i as f64 * 36.0f64).to_radians());
        [45.0 + r * a.cos(), 120.0 + r * a.sin()]
    }).collect();
    let items = [
        gr(&[el(0.0, 0.0, 60.0, 40.0), fl(red, 100.0), st(blue, 4.0, 1)].join(","), r#","p":{"k":[50,40]}"#),
        gr(&[rc(0.0, 0.0, 60.0, 44.0, 12.0), fl(green, 100.0)].join(","), r#","p":{"k":[145,40]},"r":{"k":15},"s":{"k":[100,80]}"#),
        gr(&format!(r#"{{"ty":"sr","sy":1,"p":{{"k":[0,0]}},"pt":{{"k":5}},"r":{{"k":10}},"or":{{"k":34}},"os":{{"k":0}},"ir":{{"k":15}},"is":{{"k":0}}}},{}"#, fl(blue, 50.0)), r#","p":{"k":[45,120]}"#),
        gr(&format!(r#"{},{},{{"ty":"fl","c":{{"k":[0.3,0.3,0.3]}},"o":{{"k":100}},"r":2}}"#, rc(0.0, 0.0, 50.0, 50.0, 0.0), el(0.0, 0.0, 30.0, 30.0)), r#","p":{"k":[140,120]}"#),
        gr(&format!(r#"{},{{"ty":"gf","o":{{"k":80}},"r":1,"t":1,"s":{{"k":[-60,0]}},"e":{{"k":[60,0]}},"g":{{"p":2,"k":{{"k":[0.1,1,0,0,0.9,0,0,1]}}}}}}"#, rc(0.0, 0.0, 160.0, 24.0, 0.0)), r#","p":{"k":[100,180]}"#),
    ];
    let f = file(&d, "a.json", anim(&shapes(1, "", &items.join(",")), "").as_bytes());
    let i = probe(&f).unwrap();
    let v = &i.video[0];
    assert_eq!((v.width, v.height, v.frames, v.alpha, i.duration.secs(), v.rate.fps(), &*i.color_space), (200, 200, 60, true, 2.0, 30.0, "srgb"));
    same("shapes", &f, 0, &|p| {
        let e = back(p, [50.0, 40.0], 0.0, [1.0; 2]);
        // a line of 4 around an ellipse: as far as 2 from it (by its nearest point, found by stepping along it)
        let around = e[0].abs() < 34.0 && e[1].abs() < 24.0 && !ellipse(e, 52.0, 32.0);
        let near = (0..if around { 720 } else { 0 }).map(|i| { let a = (i as f64 * 0.5).to_radians(); (e[0] - 30.0 * a.cos()).hypot(e[1] - 20.0 * a.sin()) }).fold(f64::MAX, f64::min);
        let a = over(on(near <= 2.0, blue, 1.0), on(ellipse(e, 60.0, 40.0), red, 1.0));
        // in the group the first lies on top: the fill, whose line is below it
        let a = over(on(ellipse(e, 60.0, 40.0), red, 1.0), a);
        let b = on(boxed(back(p, [145.0, 40.0], 15.0, [1.0, 0.8]), 60.0, 44.0, 12.0), green, 1.0);
        let s = on(polygon(p, &star), blue, 0.5);
        let q = back(p, [140.0, 120.0], 0.0, [1.0; 2]);
        let ring = on(boxed(q, 50.0, 50.0, 0.0) && !ellipse(q, 30.0, 30.0), [0.3; 3], 1.0);
        let g = back(p, [100.0, 180.0], 0.0, [1.0; 2]);
        let t = (((g[0] + 60.0) / 120.0 - 0.1) / 0.8).clamp(0.0, 1.0);
        let grad = on(boxed(g, 160.0, 24.0, 0.0), [1.0 - t, 0.0, t], 0.8);
        over(a, over(b, over(s, over(ring, grad))))
    });
}
#[test]
fn what_moves_is_where_the_format_says() {
    let d = folder("motion");
    let c = 0.5519150244935106 * 100.0;
    // along a quarter of a circle, eased; turned; scaled on each axis by itself; opacity; a square that becomes another
    let ks = format!(r#""p":{{"a":1,"k":[{{"t":0,"s":[50,150],"to":[0,-{c}],"ti":[-{c},0],"o":{{"x":0.4,"y":0}},"i":{{"x":0.2,"y":1}}}},{{"t":50,"s":[150,50]}}]}},"r":{{"a":1,"k":[{{"t":0,"s":[0],"o":{{"x":[0.3],"y":[0]}},"i":{{"x":[0.7],"y":[1]}}}},{{"t":60,"s":[180]}}]}},"s":{{"a":1,"k":[{{"t":0,"s":[60,100],"o":{{"x":[0.5,0],"y":[0,0]}},"i":{{"x":[0.5,1],"y":[1,1]}}}},{{"t":30,"s":[140,50]}}]}}"#);
    let a = shapes(1, &ks, &gr(&[rc(0.0, 0.0, 40.0, 24.0, 4.0), fl([0.9, 0.5, 0.1], 100.0)].join(","), ""));
    let b = shapes(2, r#""p":{"s":true,"x":{"a":1,"k":[{"t":0,"s":[20],"o":{"x":[0.6],"y":[0]},"i":{"x":[0.4],"y":[1]}},{"t":59,"s":[180]}]},"y":{"a":0,"k":175}},"o":{"a":1,"k":[{"t":0,"s":[20],"o":{"x":[0],"y":[0]},"i":{"x":[1],"y":[1]}},{"t":30,"s":[100],"h":1},{"t":45,"s":[40]}]}"#, &gr(&[el(0.0, 0.0, 30.0, 30.0), fl([0.1, 0.3, 0.9], 100.0)].join(","), ""));
    let m = r#"{"ty":"sh","ks":{"a":1,"k":[{"t":0,"s":[{"v":[[-20,-20],[20,-20],[20,20],[-20,20]],"i":[[0,0],[0,0],[0,0],[0,0]],"o":[[0,0],[0,0],[0,0],[0,0]],"c":true}],"o":{"x":0.2,"y":0},"i":{"x":0.8,"y":1}},{"t":40,"s":[{"v":[[-5,-30],[30,0],[0,25],[-30,5]],"i":[[0,0],[0,0],[0,0],[0,0]],"o":[[0,0],[0,0],[0,0],[0,0]],"c":true}]}]}}"#;
    let c = shapes(3, r#""p":{"k":[50,50]}"#, &gr(&format!("{m},{}", fl([0.2, 0.7, 0.4], 70.0)), ""));
    let f = file(&d, "a.json", anim(&[a, b, c].join(","), "").as_bytes());
    for n in FRAMES {
        let t = n as f64;
        let u = ease(0.4, 0.0, 0.2, 1.0, (t / 50.0).min(1.0)) * std::f64::consts::FRAC_PI_2;
        let at = [150.0 - 100.0 * u.cos(), 150.0 - 100.0 * u.sin()];
        let turn = 180.0 * ease(0.3, 0.0, 0.7, 1.0, t / 60.0);
        let x = (t / 30.0).min(1.0);
        let s = [0.6 + 0.8 * ease(0.5, 0.0, 0.5, 1.0, x), 1.0 - 0.5 * x];
        let bx = 20.0 + 160.0 * ease(0.6, 0.0, 0.4, 1.0, (t / 59.0).min(1.0));
        let o = if t < 30.0 { 0.2 + 0.8 * t / 30.0 } else if t < 45.0 { 1.0 } else { 0.4 };
        let w = ease(0.2, 0.0, 0.8, 1.0, (t / 40.0).min(1.0));
        let from: [P; 4] = [[-20.0, -20.0], [20.0, -20.0], [20.0, 20.0], [-20.0, 20.0]];
        let to: [P; 4] = [[-5.0, -30.0], [30.0, 0.0], [0.0, 25.0], [-30.0, 5.0]];
        let v: Vec<P> = from.iter().zip(to).map(|(a, b)| [50.0 + a[0] + (b[0] - a[0]) * w, 50.0 + a[1] + (b[1] - a[1]) * w]).collect();
        same("motion", &f, n, &|p| {
            let a = on(boxed(back(p, at, turn, s), 40.0, 24.0, 4.0), [0.9, 0.5, 0.1], 1.0);
            let b = on(ellipse([p[0] - bx, p[1] - 175.0], 30.0, 30.0), [0.1, 0.3, 0.9], o);
            over(a, over(b, on(polygon(p, &v), [0.2, 0.7, 0.4], 0.7)))
        });
    }
}
#[test]
fn trims_repeats_and_groups() {
    let d = folder("trims");
    // an arc that grows and turns, with round ends; two rings as one line; a row of squares that get smaller, fainter and turn; two discs in a group of 50 %
    let arc = gr(&format!(r#"{},{{"ty":"tm","s":{{"k":0}},"e":{{"a":1,"k":[{{"t":0,"s":[10],"o":{{"x":[0],"y":[0]}},"i":{{"x":[1],"y":[1]}}}},{{"t":50,"s":[90]}}]}},"o":{{"a":1,"k":[{{"t":0,"s":[0],"o":{{"x":[0],"y":[0]}},"i":{{"x":[1],"y":[1]}}}},{{"t":60,"s":[270]}}]}},"m":1}},{}"#, el(0.0, 0.0, 60.0, 60.0), st([0.9, 0.2, 0.2], 8.0, 2)), r#","p":{"k":[50,50]}"#);
    let line = gr(&format!(r#"{},{},{{"ty":"tm","s":{{"k":25}},"e":{{"k":75}},"o":{{"k":0}},"m":2}},{}"#, el(0.0, 0.0, 40.0, 40.0), el(50.0, 0.0, 40.0, 40.0), st([0.2, 0.2, 0.8], 6.0, 1)), r#","p":{"k":[120,50]}"#);
    let row = gr(&format!(r#"{},{},{{"ty":"rp","c":{{"k":5}},"o":{{"k":0}},"m":1,"tr":{{"p":{{"k":[30,4]}},"a":{{"k":[0,0]}},"s":{{"k":[90,90]}},"r":{{"k":12}},"so":{{"k":100}},"eo":{{"k":20}}}}}}"#, rc(0.0, 0.0, 20.0, 20.0, 0.0), fl([0.1, 0.6, 0.5], 100.0)), r#","p":{"k":[25,120]}"#);
    let group = gr(&[gr(&[el(-10.0, 0.0, 40.0, 40.0), fl([0.8, 0.2, 0.2], 100.0)].join(","), ""), gr(&[el(10.0, 0.0, 40.0, 40.0), fl([0.2, 0.2, 0.8], 100.0)].join(","), "")].join(","), r#","p":{"k":[60,172]},"o":{"k":50}"#);
    let f = file(&d, "a.json", anim(&shapes(1, "", &[arc, line, row, group].join(",")), "").as_bytes());
    for n in FRAMES {
        let t = n as f64;
        let (e, o) = ((10.0 + 80.0 * (t / 50.0).min(1.0)) * 3.6, 270.0 * t / 60.0);
        same("trims", &f, n, &|p| {
            // from the top, clockwise
            let q = back(p, [50.0, 50.0], 0.0, [1.0; 2]);
            let w = (q[0].atan2(-q[1]).to_degrees() - o).rem_euclid(360.0);
            let end = |deg: f64| { let a = (deg + o).to_radians(); (q[0] - 30.0 * a.sin()).hypot(q[1] + 30.0 * a.cos()) <= 4.0 };
            let a = on((q[0].hypot(q[1]) - 30.0).abs() <= 4.0 && w <= e || end(0.0) || end(e), [0.9, 0.2, 0.2], 1.0);
            // half of each: the first from its half on, the second up to its half
            let r = back(p, [120.0, 50.0], 0.0, [1.0; 2]);
            let l = (r[0].hypot(r[1]) - 20.0).abs() <= 3.0 && r[0] <= 0.0 || ((r[0] - 50.0).hypot(r[1]) - 20.0).abs() <= 3.0 && r[0] >= 50.0;
            let b = on(l, [0.2, 0.2, 0.8], 1.0);
            let mut c = [0.0; 4];
            for k in 0..5 {
                let x = k as f64;
                let s = 0.9f64.powf(x);
                let i = back(p, [25.0 + 30.0 * x, 120.0 + 4.0 * x], 12.0 * x, [s, s]);
                c = over(on(boxed(i, 20.0, 20.0, 0.0), [0.1, 0.6, 0.5], 1.0 - 0.8 * x / 4.0), c)
            }
            let g = back(p, [60.0, 172.0], 0.0, [1.0; 2]);
            let mut m = over(on(ellipse([g[0] + 10.0, g[1]], 40.0, 40.0), [0.8, 0.2, 0.2], 1.0), on(ellipse([g[0] - 10.0, g[1]], 40.0, 40.0), [0.2, 0.2, 0.8], 1.0));
            m[3] *= 0.5;
            over(a, over(b, over(c, m)))
        });
    }
}
#[test]
fn mattes_masks_parents() {
    let d = folder("mattes");
    let hex = |ind: i32, ks: &str, more: &str, c: &str| layer(1, ind, ks, &format!(r#","sw":100,"sh":100,"sc":"{c}"{more}"#));
    let layers = [
        shapes(1, "", &gr(&[el(50.0, 50.0, 70.0, 70.0), fl([1.0; 3], 70.0)].join(","), "")).replace("\"st\":0", "\"st\":0,\"td\":1"),
        hex(2, "", r#","tt":1"#, "#e04020"),
        shapes(3, r#""p":{"k":[150,50]},"r":{"a":1,"k":[{"t":0,"s":[0],"o":{"x":[0],"y":[0]},"i":{"x":[1],"y":[1]}},{"t":60,"s":[90]}]}"#, &gr(&[rc(0.0, 0.0, 60.0, 30.0, 0.0), fl([1.0; 3], 100.0)].join(","), "")).replace("\"st\":0", "\"st\":0,\"td\":1"),
        shapes(4, r#""p":{"k":[150,50]}"#, &gr(&[el(0.0, 0.0, 80.0, 80.0), fl([0.1, 0.5, 0.9], 100.0)].join(","), "")).replace("\"st\":0", "\"st\":0,\"tt\":2"),
        layer(4, 5, "", &format!(r#","masksProperties":[{{"inv":false,"mode":"a","pt":{{"k":{{"v":[[10,110],[90,110],[90,190],[10,190]],"i":[[0,0],[0,0],[0,0],[0,0]],"o":[[0,0],[0,0],[0,0],[0,0]],"c":true}}}},"o":{{"k":100}}}},{{"inv":false,"mode":"s","pt":{{"k":{{"v":[[50,130],[75,150],[50,170],[25,150]],"i":[[0,0],[0,0],[0,0],[0,0]],"o":[[0,0],[0,0],[0,0],[0,0]],"c":true}}}},"o":{{"k":60}}}}],"shapes":[{}]"#, gr(&[rc(50.0, 150.0, 120.0, 60.0, 0.0), fl([0.2, 0.6, 0.2], 100.0)].join(","), ""))),
        layer(3, 6, r#""p":{"k":[150,150]},"r":{"a":1,"k":[{"t":0,"s":[0],"o":{"x":[0],"y":[0]},"i":{"x":[1],"y":[1]}},{"t":60,"s":[120]}]},"s":{"k":[80,80]},"o":{"k":5}"#, ""),
        shapes(7, r#""o":{"k":60}"#, &gr(&[rc(-15.0, 0.0, 40.0, 40.0, 0.0), fl([0.8, 0.2, 0.2], 100.0)].join(","), "")).replace("\"st\":0", "\"st\":0,\"parent\":6"),
        shapes(8, "", &gr(&format!(r#"{},{{"ty":"gf","o":{{"k":100}},"r":1,"t":1,"s":{{"k":[100,0]}},"e":{{"k":[200,0]}},"g":{{"p":2,"k":{{"k":[0,0,0,0,1,1,1,1]}}}}}}"#, rc(150.0, 190.0, 100.0, 20.0, 0.0)), "")).replace("\"st\":0", "\"st\":0,\"td\":1"),
        layer(1, 9, "", r##","tt":3,"sw":200,"sh":200,"sc":"#30a0d0""##),
    ];
    let f = file(&d, "a.json", anim(&layers.join(","), "").as_bytes());
    for n in FRAMES {
        let t = n as f64;
        same("mattes", &f, n, &|p| {
            let a = on(ellipse([p[0] - 50.0, p[1] - 50.0], 70.0, 70.0), [224.0 / 255.0, 64.0 / 255.0, 32.0 / 255.0], 0.7);
            let q = [p[0] - 150.0, p[1] - 50.0];
            let b = on(ellipse(q, 80.0, 80.0) && !boxed(back(p, [150.0, 50.0], 1.5 * t, [1.0; 2]), 60.0, 30.0, 0.0), [0.1, 0.5, 0.9], 1.0);
            let m = boxed([p[0] - 50.0, p[1] - 150.0], 80.0, 80.0, 0.0) as u8 as f64 * if polygon(p, &[[50.0, 130.0], [75.0, 150.0], [50.0, 170.0], [25.0, 150.0]]) { 0.4 } else { 1.0 };
            let c = on(boxed([p[0] - 50.0, p[1] - 150.0], 120.0, 60.0, 0.0), [0.2, 0.6, 0.2], m);
            let e = back(p, [150.0, 150.0], 2.0 * t, [0.8; 2]);
            let child = on(boxed([e[0] + 15.0, e[1]], 40.0, 40.0, 0.0), [0.8, 0.2, 0.2], 0.6);
            let l = on(boxed([p[0] - 150.0, p[1] - 190.0], 100.0, 20.0, 0.0), [48.0 / 255.0, 160.0 / 255.0, 208.0 / 255.0], ((p[0] - 100.0) / 100.0).clamp(0.0, 1.0));
            over(a, over(b, over(c, over(child, l))))
        });
    }
}
#[test]
fn compositions_in_their_own_time() {
    let d = folder("precomps");
    let inner = format!("{},{}", shapes(1, r#""p":{"a":1,"k":[{"t":0,"s":[10,40],"o":{"x":0.5,"y":0},"i":{"x":0.5,"y":1}},{"t":30,"s":[90,40]}]}"#, &gr(&[rc(0.0, 0.0, 24.0, 24.0, 4.0), fl([0.95, 0.6, 0.1], 100.0)].join(","), "")), layer(1, 2, "", r##","sw":100,"sh":80,"sc":"#203050""##));
    let pre = |ind: i32, ks: &str, more: &str| layer(0, ind, ks, &format!(r#","refId":"pre","w":100,"h":80{more}"#));
    let layers = [
        pre(1, r#""p":{"k":[0,10]}"#, ""),
        pre(2, r#""p":{"k":[100,10]},"o":{"k":80}"#, "").replace("\"st\":0", "\"st\":8,\"sr\":2").replace("\"ip\":0", "\"ip\":8"),
        pre(3, r#""p":{"k":[0,110]},"s":{"k":[90,90]}"#, r#","tm":{"a":1,"k":[{"t":0,"s":[1],"o":{"x":[0],"y":[0]},"i":{"x":[1],"y":[1]}},{"t":60,"s":[0]}]}"#),
    ];
    let f = file(&d, "a.json", anim(&layers.join(","), &format!(r#","assets":[{{"id":"pre","nm":"Pre","layers":[{inner}]}}]"#)).as_bytes());
    for n in FRAMES {
        let t = n as f64;
        let picture = |p: P, at: f64| -> [f64; 4] {
            if !(0.0..60.0).contains(&at) || !(0.0..100.0).contains(&p[0]) || !(0.0..80.0).contains(&p[1]) {
                return [0.0; 4];
            }
            let x = 10.0 + 80.0 * ease(0.5, 0.0, 0.5, 1.0, (at / 30.0).min(1.0));
            over(on(boxed([p[0] - x, p[1] - 40.0], 24.0, 24.0, 4.0), [0.95, 0.6, 0.1], 1.0), [32.0 / 255.0, 48.0 / 255.0, 80.0 / 255.0, 1.0])
        };
        same("precomps", &f, n, &|p| {
            let a = picture([p[0], p[1] - 10.0], t);
            let mut b = if t >= 8.0 { picture([p[0] - 100.0, p[1] - 10.0], (t - 8.0) / 2.0) } else { [0.0; 4] };
            b[3] *= 0.8;
            let c = picture([p[0] / 0.9, (p[1] - 110.0) / 0.9], 30.0 * (1.0 - t / 60.0));
            over(a, over(b, c))
        });
    }
}
fn ink(px: &[[f64; 4]], w: usize) -> ([usize; 4], usize) {
    let (mut b, mut n) = ([usize::MAX, usize::MAX, 0, 0], 0);
    for (i, c) in px.iter().enumerate().filter(|c| c.1[3] > 0.5) {
        let (x, y) = (i % w, i / w);
        b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
        let _ = c;
        n += 1
    }
    (b, n)
}
/// Texts stand where they are put, by their side; other words and colours in their place; Han has its own letters, not boxes.
#[test]
fn texts_and_what_stands_in_their_place() {
    let d = folder("texts");
    let t = |ind: i32, p: &str, j: i32, s: f64, text: &str| layer(5, ind, &format!(r#""p":{{"k":{p}}}"#), &format!(r#","t":{{"d":{{"k":[{{"t":0,"s":{{"s":{s},"f":"F","t":"{text}","j":{j},"tr":0,"lh":34,"ls":0,"fc":[0.1,0.2,0.6]}}}}]}},"a":[]}}"#));
    let fonts = r#","fonts":{"list":[{"fName":"F","fFamily":"Helvetica","fStyle":"Bold"}]}"#;
    let f = file(&d, "a.json", anim(&t(1, "[100,90]", 2, 28.0, "HELLO\\rHH"), fonts).as_bytes());
    let (w, _, px) = decoded(&f, 0, 0, &[]);
    let (b, n) = ink(&px, w);
    // capitals of 28 are 0.72 x 28 high; two lines 34 apart; centred
    assert!(((90 - b[1]) as f64 - 20.1).abs() < 1.5 && (b[3] as f64 - 124.0).abs() <= 1.0 && ((b[0] + b[2]) as f64 / 2.0 - 100.0).abs() < 1.5 && n > 400, "{b:?} {n}");
    for (j, side) in [(0, 0), (1, 2)] {
        let f = file(&d, &format!("j{j}.json"), anim(&t(1, "[100,90]", j, 28.0, "HELLO"), fonts).as_bytes());
        let (w, _, px) = decoded(&f, 0, 0, &[]);
        let b = ink(&px, w).0;
        assert!((b[side] as f64 - 100.0).abs() < 4.0 && (b[2 - side] as f64 - 100.0).abs() > 40.0, "{j}: {b:?}");
    }
    let colour = |px: &[[f64; 4]]| { let c = px.iter().max_by(|a, b| a[3].total_cmp(&b[3])).unwrap(); [c[0], c[1], c[2]].map(|v| (v * 255.0).round() as i32) };
    assert_eq!(colour(&px), [26, 51, 153]);
    let (_, _, q) = decoded(&f, 0, 0, &[("text:L1", "A"), ("color:L1", "#ff8000")]);
    assert!(ink(&q, w).1 < n / 3 && colour(&q) == [255, 128, 0], "{:?}", colour(&q));
    // letters of other scripts are their own: each covers other pixels than the other
    let shot = |s: &str| decoded(&f, 0, 0, &[("text:L1", s)]).2;
    let all: Vec<Vec<[f64; 4]>> = ["你", "好", "か", "한", "ส", "é"].iter().map(|s| shot(s)).collect();
    for (i, a) in all.iter().enumerate() {
        assert!(ink(a, w).1 > 40, "{i}");
        assert!(all[..i].iter().all(|b| a.iter().zip(b).filter(|(x, y)| (x[3] - y[3]).abs() > 0.5).count() > 40), "{i}")
    }
    // a colour of a shape, by its name; a slot of the file
    let g = file(&d, "c.json", anim(&shapes(1, "", &gr(&[el(100.0, 100.0, 80.0, 80.0), fl([1.0, 0.0, 0.0], 100.0)].join(","), "")), "").as_bytes());
    let i = probe(&g).unwrap();
    assert_eq!(i.slots().iter().map(|s| (s.id.as_str(), s.kind.as_str(), s.value.as_str())).collect::<Vec<_>>(), [("color:L1/G/Fill", "color", "#ff0000")]);
    assert_eq!(decoded(&g, 0, 0, &[("color:L1/G/Fill", "#00ff80")]).2[100 * W + 100], [0.0, 1.0, 128.0 / 255.0, 1.0].map(|v: f64| (v * 65535.0).round() / 65535.0));
    let i = probe(&f).unwrap();
    assert_eq!(i.slots().iter().map(|s| (s.id.as_str(), s.value.as_str())).collect::<Vec<_>>(), [("text:L1", "HELLO\nHH"), ("color:L1", "#1a3399")]);
}
fn png(w: u32, h: u32, c: [u8; 4]) -> Vec<u8> {
    // (stored, not compressed)
    let crc = |d: &[u8]| !d.iter().fold(!0u32, |mut c, b| { c ^= *b as u32; for _ in 0..8 { c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg()) } c });
    let mut o = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |k: &[u8], d: &[u8]| { let b = [k, d].concat(); o.extend((d.len() as u32).to_be_bytes()); o.extend(&b); o.extend(crc(&b).to_be_bytes()) };
    chunk(b"IHDR", &[&w.to_be_bytes()[..], &h.to_be_bytes(), &[8, 6, 0, 0, 0]].concat());
    let raw: Vec<u8> = (0..h).flat_map(|_| std::iter::once(0u8).chain((0..w).flat_map(move |_| c))).collect();
    let (mut a, mut b) = (1u32, 0u32);
    raw.iter().for_each(|x| { a = (a + *x as u32) % 65521; b = (b + a) % 65521 });
    let mut z = vec![0x78, 1, 1];
    z.extend((raw.len() as u16).to_le_bytes());
    z.extend((!(raw.len() as u16)).to_le_bytes());
    z.extend(&raw);
    z.extend((b << 16 | a).to_be_bytes());
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    o
}
/// Pictures: in the file, beside it, in the archive; never from elsewhere. Archives of both versions, and which of their animations.
#[test]
fn pictures_and_archives() {
    let d = folder("pictures");
    let green = png(10, 10, [0, 255, 0, 255]);
    let show = |p: &str, u: &str| anim(&layer(2, 1, r#""p":{"k":[50,50]},"s":{"k":[1000,1000]}"#, r#","refId":"i""#), &format!(r#","assets":[{{"id":"i","w":10,"h":10,"u":"{u}","p":"{p}","e":0}}]"#));
    let at = |f: &Path| decoded(f, 0, 0, &[]).2[100 * W + 100];
    let here = file(&d, "here.json", show(&format!("data:image/png;base64,{}", base64_encode(&green)), "").as_bytes());
    assert_eq!(at(&here), [0.0, 1.0, 0.0, 1.0]);
    std::fs::create_dir_all(d.join("images")).unwrap();
    file(&d.join("images"), "g.png", &green);
    assert_eq!(at(&file(&d, "beside.json", show("g.png", "images/").as_bytes())), [0.0, 1.0, 0.0, 1.0]);
    // outside of its folder there is nothing for it
    let sub = d.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    for (n, p, u) in [("up", "g.png", "../images/"), ("abs", "g.png", &*format!("{}/images/", d.display())), ("url", "g.png", "file:///")] {
        assert_eq!(at(&file(&sub, &format!("{n}.json"), show(p, u).as_bytes()))[3], 0.0, "{n}");
    }
    std::os::unix::fs::symlink(d.join("images/g.png"), sub.join("link.png")).unwrap();
    assert_eq!(at(&file(&sub, "link.json", show("link.png", "").as_bytes()))[3], 0.0, "a link out of the folder");
    let dot = |c: [f64; 3]| anim(&shapes(1, "", &gr(&[el(100.0, 100.0, 80.0, 80.0), fl(c, 100.0)].join(","), "")), "").into_bytes();
    for (n, dir, pics) in [("v1", "animations", "images"), ("v2", "a", "i")] {
        let m = br#"{"version":"1","animations":[{"id":"one"},{"id":"two"},{"id":"pic"}]}"#.to_vec();
        let z = zip::write(&[("manifest.json".into(), m), (format!("{dir}/one.json"), dot([1.0, 0.0, 0.0])), (format!("{dir}/two.json"), dot([0.0, 0.0, 1.0])), (format!("{dir}/pic.json"), show("g.png", "/images/").into_bytes()), (format!("{pics}/g.png"), green.clone())]).unwrap();
        let f = file(&d, &format!("{n}.lottie"), &z);
        assert_eq!(probe(&f).unwrap().meta["pages"], "3");
        let part = |part: u16| {
            let s = open_video(&f, 0, OpenOptions { downscale: 0, decode: Decode { part, ..Default::default() }, ..Default::default() }).unwrap();
            let v = s.get(0).unwrap();
            v.pb.map_read(0, |d, row| { let o = 100 * row + 100 * 8; [0, 1, 2].map(|c| d[o + c * 2 + 1] > 127) }).unwrap()
        };
        assert_eq!([part(0), part(1), part(2)], [[true, false, false], [true, false, false], [false, false, true]], "{n}");
        // (an address that begins with a slash is none in an archive)
        let _ = part(3);
        assert!(open_video(&f, 0, OpenOptions { downscale: 0, decode: Decode { part: 4, ..Default::default() }, ..Default::default() }).is_err_and(|e| format!("{e:#}").contains("has 3 animations")));
    }
}
/// Damaged and hostile files are refused with a reason, or drawn as far as they can be, in a bounded time.
#[test]
fn files_of_strangers() {
    let d = folder("strangers");
    for (n, b, says) in [("a.json", &b"{\"v\":\"5\",\"layers\":[],\"fr\":30}"[..], "has no 'w'"), ("b.json", b"{\"layers\":[],\"fr\":30,\"op\":", "no JSON"), ("c.lottie", b"PK\x03\x04nothing", "no .lottie"), ("d.lottie", b"hello", "no JSON"), ("e.lottie", b"", "no JSON")] {
        let f = file(&d, n, b);
        let e = format!("{:#}", probe(&f).unwrap_err());
        assert!(e.contains(says), "{n}: {e}");
    }
    // other JSON is no film
    assert!(!is_lottie(&file(&d, "other.json", b"{\"name\":\"x\",\"version\":\"1.0\"}")) && is_lottie(&file(&d, "x.json", anim("", "").as_bytes())));
    let mask = r#"{"mode":"a","pt":{"k":{"v":[[0,0],[200,0],[200,200]],"i":[[0,0],[0,0],[0,0]],"o":[[0,0],[0,0],[0,0]],"c":true}},"o":{"k":100}}"#;
    let many = layer(4, 1, "", &format!(r#","masksProperties":[{}],"shapes":[{}]"#, vec![mask; 250].join(","), gr(&[el(100.0, 100.0, 80.0, 80.0), fl([1.0, 0.0, 0.0], 100.0)].join(","), "")));
    let f = file(&d, "many.json", anim(&vec![many; 20].join(","), "").as_bytes());
    let t = std::time::Instant::now();
    let s = open_video(&f, 0, OpenOptions::default()).unwrap();
    let r = s.get(0);
    assert!(r.is_err_and(|e| format!("{e:#}").contains("more masks")) && t.elapsed().as_secs_f64() < 60.0, "{:?}", t.elapsed());
    let wide = anim("", "").replace("\"w\":200", "\"w\":16000").replace("\"h\":200", "\"h\":16000");
    assert!(probe(&file(&d, "wide.json", wide.as_bytes())).is_ok());
}
/// Every frame in any order is the same; the last one stays; it is found by its time.
#[test]
fn frames_by_their_times() {
    let d = folder("times");
    let l = shapes(1, r#""p":{"a":1,"k":[{"t":0,"s":[0,100],"o":{"x":0,"y":0},"i":{"x":1,"y":1}},{"t":60,"s":[200,100]}]}"#, &gr(&[el(0.0, 0.0, 30.0, 30.0), fl([1.0, 1.0, 1.0], 100.0)].join(","), ""));
    let f = file(&d, "a.json", anim(&l, "").replace("\"fr\":30", "\"fr\":29.97").as_bytes());
    let i = probe(&f).unwrap();
    assert_eq!((i.video[0].rate, i.video[0].frames), (FrameRate::new(30000, 1001), 60));
    let s = open_video(&f, 0, OpenOptions::default()).unwrap();
    let middle = |n: i64| { let (w, _, px) = decoded(&f, n, 0, &[]); let b = ink(&px, w).0; (b[0] + b[2]) as f64 / 2.0 };
    for n in [10, 50, 30, 20] {
        assert!((middle(n) - 200.0 * n as f64 / 60.0).abs() < 1.0, "{n}: {}", middle(n));
        assert_eq!(s.frame_at(i.video[0].rate.from_frame(n)), n);
    }
    assert_eq!(decoded(&f, 25, 0, &[]).2, decoded(&f, 25, 0, &[]).2);
}
