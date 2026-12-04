//! Mends of what judge thirteen found on 233840f3 : gradients of Lottie animations, chained Ogg.
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};

// ------------------------------------------------------------------ Lottie
/// The picture of a frame, premultiplied, 0 to 1.
fn drawn(name: &str, text: &str) -> (usize, usize, Vec<[f64; 4]>) {
    let d = dir().join("out").join(format!("{}-b14", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join(format!("{name}.json"));
    std::fs::write(&f, text).unwrap();
    let s = open_video(&f, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    let v = s.get(0).unwrap_or_else(|e| panic!("{e:#}"));
    let (w, h) = (v.pb.width() as usize, v.pb.height() as usize);
    let px = v.pb.map_read(0, |d, row| (0..w * h).map(|i| { let o = i / w * row + i % w * 8; std::array::from_fn(|c| u16::from_le_bytes([d[o + c * 2], d[o + c * 2 + 1]]) as f64 / 65535.0) }).collect()).unwrap();
    drop(s);
    std::fs::remove_file(&f).unwrap();
    // (straight in the frame)
    (w, h, px)
}
fn lab(c: [f64; 3]) -> [f64; 3] {
    let l = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    let x = (0.4124 * l[0] + 0.3576 * l[1] + 0.1805 * l[2]) / 0.95047;
    let y = 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2];
    let z = (0.0193 * l[0] + 0.1192 * l[1] + 0.9505 * l[2]) / 1.08883;
    let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    [116.0 * f(y) - 16.0, 500.0 * (f(x) - f(y)), 200.0 * (f(y) - f(z))]
}
/// What lies over black, grey and white, the farthest of the three.
fn far(got: [f64; 4], want: [f64; 4]) -> f64 {
    [0.0, 0.5, 1.0].into_iter().map(|g| {
        let (p, q) = (lab(std::array::from_fn(|c| got[c] * got[3] + g * (1.0 - got[3]))), lab(std::array::from_fn(|c| want[c] * want[3] + g * (1.0 - want[3]))));
        (0..3).map(|c| (p[c] - q[c]).powi(2)).sum::<f64>().sqrt()
    }).fold(0.0, f64::max)
}
/// Straight colours at places, and how much is seen at places of their own.
struct Grad {
    colors: Vec<(f64, [f64; 3])>,
    alphas: Vec<(f64, f64)>,
}
fn between<const N: usize>(l: &[(f64, [f64; N])], t: f64) -> [f64; N] {
    if t < l[0].0 {
        return l[0].1;
    }
    let Some(i) = (0..l.len() - 1).rev().find(|i| l[*i].0 <= t && t < l[i + 1].0) else { return l[l.len() - 1].1 };
    let k = (t - l[i].0) / (l[i + 1].0 - l[i].0);
    std::array::from_fn(|c| l[i].1[c] + (l[i + 1].1[c] - l[i].1[c]) * k)
}
impl Grad {
    fn at(&self, t: f64) -> [f64; 4] {
        let c = between(&self.colors, t);
        let a = if self.alphas.is_empty() { 1.0 } else { between(&self.alphas.iter().map(|a| (a.0, [a.1])).collect::<Vec<_>>(), t)[0] };
        [c[0], c[1], c[2], a]
    }
    fn json(&self) -> String {
        let k: Vec<String> = self.colors.iter().flat_map(|(o, c)| [*o, c[0], c[1], c[2]]).chain(self.alphas.iter().flat_map(|a| [a.0, a.1])).map(|x| x.to_string()).collect();
        format!(r#"{{"p":{},"k":{{"a":0,"k":[{}]}}}}"#, self.colors.len(), k.join(","))
    }
}
fn hues() -> Grad {
    Grad { colors: vec![(0.0, [1.0, 0.0, 0.2]), (0.2, [0.0, 0.9, 0.1]), (0.7, [0.8, 0.1, 1.0]), (1.0, [0.1, 1.0, 0.3])], alphas: vec![] }
}
/// Along a line, around a centre, from a focus; steep and long, turned and stretched; in a fill and in a stroke; what is seen of it changes on the way: every pixel that
/// no outline crosses is what the format says of its middle.
#[test]
fn gradients_are_what_the_format_says() {
    home();
    let see = Grad { alphas: vec![(0.0, 1.0), (0.5, 0.25), (0.9, 0.8)], ..hues() };
    let two = Grad { colors: vec![(0.1, [0.0, 0.0, 0.0]), (0.8, [1.0, 1.0, 1.0])], alphas: vec![] };
    let (mut bad, mut n, mut means) = (vec![], 0, 0);
    for (name, g) in [("hues", hues()), ("seen", see), ("two", two)] {
        for radial in [false, true] {
            for (h, a) in if radial { vec![(0.0, 0.0), (60.0, 0.0), (-45.0, 70.0), (95.0, 200.0)] } else { vec![(0.0, 0.0)] } {
                // (the size that it is drawn at, how far it is turned and stretched)
                for (scale, turn, skew) in [(100.0, 0.0, 1.0), (14.0, 0.0, 1.0), (33.0, 37.0, 1.0), (250.0, -120.0, 0.4), (60.0, 61.0, 2.3)] {
                    for stroke in [false, true] {
                        let (s, e) = ([-30.0f64, -11.0f64], [42.0f64, 17.0f64]);
                        let kind = if stroke { r#""ty":"gs","lc":1,"lj":1,"ml":4,"w":{"k":700}"# } else { r#""ty":"gf","r":1"# };
                        let form = if stroke { r#"{"ty":"sh","ks":{"k":{"v":[[-400,0],[400,0]],"i":[[0,0],[0,0]],"o":[[0,0],[0,0]],"c":false}}}"# } else { r#"{"ty":"rc","p":{"k":[0,0]},"s":{"k":[6000,6000]},"r":{"k":0}}"# };
                        let text = format!(r#"{{"v":"5.7.0","fr":30,"ip":0,"op":60,"w":120,"h":90,"layers":[{{"ty":4,"ind":1,"ip":0,"op":60,"st":0,"ks":{{"p":{{"k":[61.3,44.2]}},"s":{{"k":[{scale},{}]}},"r":{{"k":{turn}}}}},"shapes":[{{"ty":"gr","it":[{form},{{{kind},"o":{{"k":70}},"t":{},"g":{},"s":{{"k":[{},{}]}},"e":{{"k":[{},{}]}},"h":{{"k":{h}}},"a":{{"k":{a}}}}},{{"ty":"tr"}}]}}]}}]}}"#, scale * skew, 1 + radial as u8, g.json(), s[0], s[1], e[0], e[1]);
                        let (w, hh, got) = drawn("g", &text);
                        let k = w as f64 / 120.0;
                        let (sn, c) = f64::to_radians(turn).sin_cos();
                        let d = [e[0] - s[0], e[1] - s[1]];
                        let r = d[0].hypot(d[1]);
                        let way = d[1].atan2(d[0]) + (a as f64).to_radians();
                        let share = (h as f64 / 100.0).clamp(-0.99, 0.99);
                        let focus = [s[0] + way.cos() * share * r, s[1] + way.sin() * share * r];
                        for i in 0..w * hh {
                            let (x, y) = (((i % w) as f64 + 0.5) / k - 61.3, ((i / w) as f64 + 0.5) / k - 44.2);
                            let p = [(x * c + y * sn) / scale * 100.0, (-x * sn + y * c) / (scale * skew) * 100.0];
                            if stroke && (p[0].abs() > 380.0 || p[1].abs() > 340.0) {
                                continue;
                            }
                            let along = |p: [f64; 2]| if radial {
                                // the circle that goes through it, found by halving (no formula)
                                let inside = |t: f64| (p[0] - focus[0] - t * (s[0] - focus[0])).hypot(p[1] - focus[1] - t * (s[1] - focus[1])) <= t * r;
                                let (mut lo, mut hi) = (0.0, 1e4);
                                for _ in 0..80 {
                                    let m = (lo + hi) / 2.0;
                                    if inside(m) { hi = m } else { lo = m }
                                }
                                hi
                            } else {
                                ((p[0] - s[0]) * d[0] + (p[1] - s[1]) * d[1]) / (r * r)
                            };
                            let mut want = g.at(along(p));
                            want[3] *= 0.7;
                            n += 1;
                            let mut q = far(got[i], want);
                            // (where colours run together within a pixel: its mean)
                            if q > 0.5 {
                                let mut sum = [0.0; 4];
                                for j in 0..256 {
                                    let (u, v) = (x + (((j % 16) as f64 + 0.5) / 16.0 - 0.5) / k, y + (((j / 16) as f64 + 0.5) / 16.0 - 0.5) / k);
                                    let c4 = g.at(along([(u * c + v * sn) / scale * 100.0, (-u * sn + v * c) / (scale * skew) * 100.0]));
                                    sum = [sum[0] + c4[0] * c4[3], sum[1] + c4[1] * c4[3], sum[2] + c4[2] * c4[3], sum[3] + c4[3]]
                                }
                                q = q.min(far(got[i], [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], sum[3] / 256.0 * 0.7]));
                                means += 1
                            }
                            if q > 1.0 {
                                bad.push(format!("{name} radial {radial} {h} {a}, {scale} % {turn}° {skew}, stroke {stroke}: {q:.2} at {},{}: {:.3?}, not {want:.3?}", i % w, i / w, got[i]));
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    println!("{n} pixels, {means} of them by their mean");
    assert!(bad.is_empty() && n > 500_000 && means < n / 1000, "{} {bad:#?}", bad.len());
}
/// Two stops in one place are an edge, smooth as any edge is, and what is shorter than a pixel is as much of it as there is; a line of no length is its last stop.
#[test]
fn gradients_shorter_than_a_pixel() {
    home();
    let shape = |g: &Grad, s: [f64; 2], e: [f64; 2], radial: bool| {
        let text = format!(r#"{{"v":"5.7.0","fr":30,"ip":0,"op":60,"w":100,"h":20,"layers":[{{"ty":4,"ind":1,"ip":0,"op":60,"st":0,"ks":{{}},"shapes":[{{"ty":"gr","it":[{{"ty":"rc","p":{{"k":[50,10]}},"s":{{"k":[200,60]}},"r":{{"k":0}}}},{{"ty":"gf","o":{{"k":100}},"r":1,"t":{},"g":{},"s":{{"k":[{},{}]}},"e":{{"k":[{},{}]}},"h":{{"k":0}},"a":{{"k":0}}}},{{"ty":"tr"}}]}}]}}]}}"#, 1 + radial as u8, g.json(), s[0], s[1], e[0], e[1]);
        drawn("s", &text)
    };
    let edge = Grad { colors: vec![(0.0, [0.0; 3]), (0.5, [0.0; 3]), (0.5, [1.0; 3]), (1.0, [1.0; 3])], alphas: vec![] };
    let (w, _, px) = shape(&edge, [0.0, 10.0], [100.5, 10.0], false);
    assert_eq!(w, 100);
    // it lies at 50.25: a quarter of the pixel is dark
    let row: Vec<f64> = (0..w).map(|x| px[10 * w + x][0]).collect();
    assert!(row[..50].iter().all(|v| *v < 0.001) && row[51..].iter().all(|v| *v > 0.999) && (row[50] - 0.75).abs() < 0.07, "{:?}", &row[48..53]);
    // sixty stops of black and white in six pixels: grey
    let many = Grad { colors: (0..61).map(|i| (i as f64 / 60.0, [(i % 2) as f64; 3])).collect(), alphas: vec![] };
    let (_, _, px) = shape(&many, [47.0, 10.0], [53.0, 10.0], false);
    assert!((47..53).all(|x| (px[10 * w + x][0] - 0.5).abs() < 0.06), "{:?}", (45..55).map(|x| px[10 * w + x][0]).collect::<Vec<_>>());
    for radial in [false, true] {
        let (_, _, px) = shape(&hues(), [20.0, 10.0], [20.0, 10.0], radial);
        assert!(px.iter().all(|p| far(*p, [0.1, 1.0, 0.3, 1.0]) < 0.5), "{:?}", px[0]);
    }
}
/// Edges: the mean of a frame. Rectangles, ellipses, what is turned, over each other, in flat colours and gradients, against what is covered of every pixel (1,024 places
/// of it), over black, grey and white.
#[test]
fn edges_by_the_mean_of_a_frame() {
    home();
    let mut means = vec![];
    for n in 0..12 {
        let f = |k: usize, a: f64, b: f64| a + (b - a) * ((n * 37 + k * 61) % 97) as f64 / 97.0;
        let mut layers = vec![];
        let mut forms: Vec<([f64; 2], [f64; 2], f64, bool, [f64; 3])> = vec![];
        for i in 0..4 {
            let (p, s, turn, round) = ([f(i, 20.0, 80.0), f(i + 5, 20.0, 80.0)], [f(i + 9, 12.0, 60.0), f(i + 13, 12.0, 60.0)], f(i + 17, -90.0, 90.0), (n + i) % 2 == 0);
            let c = [f(i + 21, 0.0, 1.0), f(i + 25, 0.0, 1.0), f(i + 29, 0.0, 1.0)];
            let form = if round { format!(r#"{{"ty":"el","p":{{"k":[0,0]}},"s":{{"k":[{},{}]}}}}"#, s[0], s[1]) } else { format!(r#"{{"ty":"rc","p":{{"k":[0,0]}},"s":{{"k":[{},{}]}},"r":{{"k":0}}}}"#, s[0], s[1]) };
            layers.push(format!(r#"{{"ty":4,"ind":{},"ip":0,"op":60,"st":0,"ks":{{"p":{{"k":[{},{}]}},"r":{{"k":{turn}}}}},"shapes":[{{"ty":"gr","it":[{form},{{"ty":"fl","c":{{"k":[{},{},{},1]}},"o":{{"k":80}},"r":1}},{{"ty":"tr"}}]}}]}}"#, i + 1, p[0], p[1], c[0], c[1], c[2]));
            forms.push((p, s, turn.to_radians(), round, c))
        }
        let (w, h, got) = drawn("e", &format!(r#"{{"v":"5.7.0","fr":30,"ip":0,"op":60,"w":100,"h":100,"layers":[{}]}}"#, layers.join(",")));
        assert_eq!((w, h), (100, 100));
        let mut sum = 0.0;
        for i in 0..w * h {
            // (each shape is smoothed by itself and laid over the others, as every player does)
            let mut out = [0.0f64; 4];
            for (p, s, t, round, c) in forms.iter().rev() {
                let inside = (0..1024).filter(|j| {
                    let (x, y) = ((i % w) as f64 + ((j % 32) as f64 + 0.5) / 32.0 - p[0], (i / w) as f64 + ((j / 32) as f64 + 0.5) / 32.0 - p[1]);
                    let (a, b) = (x * t.cos() + y * t.sin(), -x * t.sin() + y * t.cos());
                    if *round { (a / s[0] * 2.0).hypot(b / s[1] * 2.0) <= 1.0 } else { a.abs() <= s[0] / 2.0 && b.abs() <= s[1] / 2.0 }
                }).count() as f64 / 1024.0 * 0.8;
                for k in 0..4 {
                    out[k] = if k == 3 { 1.0 } else { c[k] } * inside + out[k] * (1.0 - inside)
                }
            }
            let want = if out[3] > 0.0 { [out[0] / out[3], out[1] / out[3], out[2] / out[3], out[3]] } else { [0.0; 4] };
            sum += far(got[i], want)
        }
        means.push(sum / (w * h) as f64)
    }
    println!("means of frames: {means:.3?}");
    assert!(means.iter().all(|m| *m < 0.5), "{means:?}");
}

#[test]
#[ignore = "measures"]
fn how_long_a_gradient_takes() {
    use pn_image::lottie::{Mat, Paint, Stop, ramp};
    let stops: Vec<Stop> = hues().colors.iter().map(|c| Stop { at: c.0, color: [c.1[0], c.1[1], c.1[2], 0.9] }).collect();
    for (what, radial, focus) in [("line", false, [100.0, 80.0]), ("round", true, [100.0, 80.0]), ("focus", true, [300.0, 80.0])] {
        let g = Paint::Gradient { radial, from: [100.0, 80.0], to: [1500.0, 900.0], focus, stops: stops.clone(), alpha: 0.9 };
        let t = std::time::Instant::now();
        for _ in 0..10 {
            std::hint::black_box(ramp(&g, &Mat::ONE, [0, 0], [1920, 1080]));
        }
        println!("{what}: {:.1} ms for 1920 x 1080", t.elapsed().as_secs_f64() * 100.0)
    }
}

// ------------------------------------------------------------------ chained Ogg
fn heard(p: &Path) -> (usize, Vec<f32>) {
    // (a copy that no run of before has decoded)
    let m = p.with_file_name(format!("{}-{}", std::process::id(), p.file_name().unwrap().to_string_lossy()));
    std::fs::copy(p, &m).unwrap();
    let a = open_audio(&m, 0, 48000).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    a.wait_ready(a.frames()).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    let mut v = vec![0.0; a.frames() as usize * a.channels() as usize];
    a.read(0, &mut v);
    std::fs::remove_file(&m).unwrap();
    (a.channels() as usize, v)
}
fn part(name: &str, n: usize, secs: f64, seed: u32, how: &[&str]) -> Option<PathBuf> {
    let layout = ["mono", "stereo", "", "", "", "5.1"][n - 1];
    let src = format!("aevalsrc=exprs={}:s=48000:d={secs}:channel_layout={layout},lowpass=f=4000", (0..n).map(|k| format!("random({})*0.6-0.3", seed as usize + k)).collect::<Vec<_>>().join("|"));
    make(&format!("b14_{name}"), |o| {
        let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &src];
        a.extend(how);
        a.push(o);
        drop(run("ffmpeg", &a))
    })
}
fn chain(name: &str, parts: &[&Path]) -> PathBuf {
    let f = parts[0].with_file_name(format!("{}-b14-{name}", std::process::id()));
    std::fs::write(&f, parts.iter().flat_map(|p| std::fs::read(p).unwrap()).collect::<Vec<_>>()).unwrap();
    f
}
/// Every part of a chained file is heard as it is by itself, to the sample, where the one before ends: parts of other lengths, coded otherwise, and one that is there
/// twice (with the same numbers).
#[test]
fn every_part_of_a_chained_file_is_heard() {
    home();
    let mut bad = vec![];
    for (codec, ext) in [("libopus", "opus"), ("libvorbis", "ogg")] {
        for n in [1usize, 2, 6] {
            let how = |q: &'static str, ms: &'static str| -> Vec<&'static str> {
                let mut v = vec!["-c:a", codec];
                if codec == "libvorbis" {
                    v.extend(["-q:a", match q { "96k" => "2", "160k" => "5", _ => "8" }])
                } else {
                    v.extend(["-b:a", q, "-frame_duration", ms]);
                    if n > 2 { v.extend(["-mapping_family", "1"]) }
                }
                v
            };
            let of = |k: &str, secs: f64, seed: u32, h: &[&str]| part(&format!("{k}{n}.{ext}"), n, secs, seed, h);
            let (Some(a), Some(b), Some(c)) = (of("a", 1.234, 1, &how("96k", "20")), of("b", 2.0217, 50, &how("160k", "60")), of("c", 0.71, 90, &how("256k", "10"))) else { return };
            let f = chain(&format!("{n}.{ext}"), &[&a, &b, &c, &a]);
            let want: Vec<Vec<f32>> = [&a, &b, &c, &a].iter().map(|p| heard(p).1).collect();
            let (ch, got) = heard(&f);
            let info = probe(&f).unwrap();
            std::fs::remove_file(&f).unwrap();
            let all: usize = want.iter().map(Vec::len).sum();
            if ch != n || got.len().abs_diff(all) > 4 * n || info.meta.contains_key("sound.unheard") {
                bad.push(format!("{codec} {n}: {} frames of {}, {:?}", got.len() / ch, all / n, info.meta.get("sound.unheard")));
                continue;
            }
            let mut at = 0;
            for (k, w) in want.iter().enumerate() {
                // (a part ends where its own frames do: at 44,100 frames a second and such it may be one beside)
                let d = w.iter().zip(&got[at..]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
                let loud = w.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
                println!("{codec} {n} part {k}: {} frames, {d:.2e} off at most (loud as {loud:.2})", w.len() / n);
                if d > 1e-5 || loud < 0.05 {
                    bad.push(format!("{codec} {n} part {k}: {d} off"))
                }
                at += w.len()
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What is of another form, or damaged, is not heard, and it is said how much; what stands behind it is heard.
#[test]
fn what_is_not_heard_of_a_chained_file_is_said() {
    home();
    let o = ["-c:a", "libopus", "-b:a", "96k"];
    let v = ["-c:a", "libvorbis", "-b:a", "128k"];
    let (Some(two), Some(one), Some(vor), Some(slow)) = (part("s.opus", 2, 1.5, 7, &o), part("m.opus", 1, 2.5, 8, &o), part("s.ogg", 2, 1.0, 9, &v), part("w.ogg", 2, 3.0, 9, &["-ar", "32000", "-c:a", "libvorbis", "-b:a", "96k"])) else { return };
    let of = |name: &str, parts: &[&Path]| {
        let f = chain(name, parts);
        let r = (heard(&f).1.len() / 2, probe(&f).unwrap().meta.get("sound.unheard").cloned().unwrap_or_default());
        std::fs::remove_file(&f).unwrap();
        r
    };
    let (n, said) = of("x.opus", &[&two, &one, &two]);
    assert!(n == 2 * 72_000 && said.contains("chained") && said.contains("2.5 s") && said.contains("opus 48000 Hz 1 ch"), "{n} {said}");
    let (n, said) = of("y.opus", &[&two, &vor, &slow]);
    assert!(n == 72_000 && said.contains("4.0 s") && said.contains("vorbis 32000 Hz 2 ch"), "{n} {said}");
    let (_, said) = of("z.ogg", &[&vor, &slow]);
    assert!(said.contains("3.0 s"), "{said}");
    // the tables of a part make no sense
    let mut b = std::fs::read(&vor).unwrap();
    let at = b.windows(7).position(|x| x == b"\x05vorbis").unwrap() + 12;
    b[at..at + 200].fill(0xff);
    let f = vor.with_file_name(format!("{}-b14-damaged.ogg", std::process::id()));
    std::fs::write(&f, b).unwrap();
    let (n, said) = of("d.ogg", &[&vor, &f, &vor]);
    std::fs::remove_file(&f).unwrap();
    assert!(n == 96_000 && said.contains("1 damaged"), "{n} {said}");
    // all of it is heard: nothing is said
    assert_eq!(of("e.opus", &[&two, &two]).1, "");
}
