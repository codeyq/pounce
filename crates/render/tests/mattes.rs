//! Windows that read a mask file: where the mask lands, what the other properties of a window do to it, missing files, both ways of drawing.
mod common;
use common::*;
use pn_base::*;
use pn_color::Mat3;
use pn_gpu::{fmt, gpu};
use pn_model::*;
use pn_render::*;
use pn_vision::camera::{CameraPath, Model, Motion};
use pn_vision::mask::{self, Mask, MaskTrack, Subject};
use pn_vision::stabilize::{Settings, Stabilization};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 640;
const H: u32 = 360;
const MEDIA: u64 = 0x0fed_cba9_8765_4321;
const NODE: Id = 901;

/// An outline of its own for each test; its mask is where the renderer looks for it.
fn named(name: &str) -> Outline {
    set_cache_dir(Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vision/mattes")));
    Outline {
        of: OutlineOf::Objects,
        frame: hash64(name.as_bytes(), std::process::id() as u64) as i64 & 0xffff_ffff,
        first: 0,
        last: 34,
        size: 320,
        ..Default::default()
    }
}
fn place(o: &Outline) -> PathBuf {
    mask::file(MEDIA, 0, o)
}
/// Middle of the disc in frame `i`, normalized.
fn center(i: i64) -> [f64; 2] {
    [0.3 + 0.01 * i as f64, 0.4 + 0.004 * i as f64]
}
/// Radius in picture heights.
const R: f64 = 0.15;
fn disc(name: &str, media: u64) -> Outline {
    let (w, h) = (320u32, 180u32);
    let mut t = MaskTrack::new(media, 0, Subject::Objects, 1, 0, w, h);
    for i in 0..30 {
        let c = center(i);
        let v = (0..w * h)
            .map(|k| {
                let (x, y) = (((k % w) as f64 + 0.5) / h as f64, ((k / w) as f64 + 0.5) / h as f64);
                let d = (x - c[0] * 16.0 / 9.0).hypot(y - c[1]);
                (((R - d) * h as f64 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8
            })
            .collect();
        t.push(&Mask { w, h, v });
    }
    let o = named(name);
    t.keep(&o).unwrap();
    if media != MEDIA {
        t.save(&place(&o)).unwrap();
    }
    o
}
struct Shot {
    s: Setup,
    w: Vec<Window>,
    node: Value,
    o: RenderOpts,
}
impl Shot {
    fn new(path: &Outline) -> Shot {
        let mut s = Setup::new(W, H);
        let m = s.clip.media;
        Arc::make_mut(s.p.media.get_mut(&m).unwrap()).info.fingerprint = MEDIA;
        let id = s.clip.id;
        Shot { s, w: vec![], node: json!({"exposure": 1.0}), o: RenderOpts { key: Some((id, NODE)), ..opts(W, H) } }.add(path, json!({}))
    }
    fn add(mut self, path: &Outline, v: Value) -> Shot {
        let mut w = Window { id: 700 + self.w.len() as Id, kind: WindowType::Matte, outline: Some(path.clone()), ..Default::default() };
        w.params.set(schemas::window(), "softness", [0.0; 4], None).unwrap();
        for (k, x) in v.as_object().unwrap() {
            w.params.set_json(schemas::window(), k, x, None).unwrap()
        }
        self.w.push(w);
        self
    }
    fn window(mut self, f: impl FnOnce(&mut Window)) -> Shot {
        f(self.w.last_mut().unwrap());
        self
    }
    fn clip(mut self, v: Value) -> Shot {
        for (k, x) in v.as_object().unwrap() {
            self.s.clip.video.set_json(schemas::clip_video(), k, x, None).unwrap()
        }
        self
    }
    fn project(mut self) -> (ProjectRef, SequenceRef) {
        let mut n = Node { id: NODE, windows: self.w, ..Default::default() };
        for (k, x) in self.node.as_object().unwrap() {
            n.params.set_json(schemas::node(), k, x, None).unwrap()
        }
        self.s.clip.grade = Some(Arc::new(Grade { nodes: vec![n], output: NODE, ..Default::default() }));
        self.s.build()
    }
    fn at(self, i: i64) -> (Pic, RenderInfo) {
        let o = self.o.clone();
        let (p, q) = self.project();
        let pic = Pic::from_fn(W as usize, H as usize, |x, y, _, _| [0.2 + 0.1 * x, 0.2 + 0.3 * y, 0.4, 1.0]);
        let rate = q.rate;
        let f = move |n: &Need| Some(frame_idx(&pic, rate.to_frame(n.about())));
        render_info(&Plan::build(&p, &q, rate.from_frame(i), &o), &f)
    }
}
/// Middle (normalized) and area (square heights) of a key.
fn blob(p: &Pic) -> ([f64; 2], f64) {
    let (mut s, mut x, mut y) = (0.0, 0.0, 0.0);
    for (i, v) in p.px.iter().enumerate() {
        let k = v[0] as f64;
        s += k;
        x += k * ((i % p.w) as f64 + 0.5);
        y += k * ((i / p.w) as f64 + 0.5);
    }
    ([x / s / p.w as f64, y / s / p.h as f64], s / (p.h * p.h) as f64)
}
fn near(p: &Pic, c: [f64; 2], area: f64, what: &str) {
    let (g, a) = blob(p);
    let d = ((g[0] - c[0]) * W as f64).hypot((g[1] - c[1]) * H as f64);
    assert!(d < 0.4, "{what}: the mask is {d:.2} px off: {g:?} {c:?}");
    assert!((a / area - 1.0).abs() < 0.02, "{what}: area {a} instead of {area}");
}
const AREA: f64 = std::f64::consts::PI * R * R;

#[test]
fn a_mask_lands_where_its_picture_is() {
    let f = disc("plain", MEDIA);
    for i in [0, 7, 29] {
        let (p, info) = Shot::new(&f).at(i);
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);
        near(&p, center(i), AREA, "as it is");
        // a crisp edge stays crisp: two and a half of its own pixels on either side
        let row = (center(i)[1] * H as f64) as usize;
        let soft = (0..W as usize).filter(|x| (0.05..0.95).contains(&p.at(*x, row)[0])).count();
        assert!(soft <= 10, "{soft}");
    }
    // moved, enlarged and turned like the picture
    let (p, _) = Shot::new(&f).clip(json!({"position": [60, 40], "zoom": [1.4, 1.4], "rotation": 25})).at(5);
    let c = center(5);
    let (x, y) = ((c[0] - 0.5) * W as f64 * 1.4, (c[1] - 0.5) * H as f64 * 1.4);
    let (s, k) = 25f64.to_radians().sin_cos();
    let at = [(x * k - y * s + 60.0) / W as f64 + 0.5, (x * s + y * k + 40.0) / H as f64 + 0.5];
    near(&p, at, AREA * 1.96, "transformed");
    let (p, _) = Shot::new(&f).clip(json!({"flip_h": true})).at(5);
    near(&p, [1.0 - c[0], c[1]], AREA, "flipped");
    // reduced: the mask is averaged
    let mut small = Shot::new(&f);
    (small.o.w, small.o.h) = (96, 54);
    let (g, a) = blob(&small.at(5).0);
    assert!(((g[0] - c[0]) * 96.0).abs() < 0.2 && (a / AREA - 1.0).abs() < 0.03, "{g:?} {a}");
    let _ = std::fs::remove_file(place(&f));
}
#[test]
fn a_mask_follows_the_stabilised_picture() {
    let f = disc("steady", MEDIA);
    let motion = (0..30)
        .map(|i| Motion {
            m: Mat3([1.0, 0.0, if i == 0 { 0.0 } else { 0.03 * (i as f64 * 1.9).sin() }, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]),
            confidence: 1.0,
            cut: false,
            sigma: 0.0,
            depth: None,
        })
        .collect();
    let path = CameraPath { first: 0, aspect: 16.0 / 9.0, model: Model::Similarity, readout: 0.5, motion };
    let st = Stabilization::new(MEDIA, 0, FrameRate::new(24, 1), path, Settings::default()).unwrap();
    let stab = Stabilize { first: 5, last: 1 << 40, ..Default::default() };
    let f2 = pn_vision::stabilize::file(MEDIA, 0, &stab);
    std::fs::create_dir_all(f2.parent().unwrap()).unwrap();
    st.save(&f2).unwrap();
    for i in [3, 12, 21] {
        let mut s = Shot::new(&f);
        s.s.clip.stabilization = Some(Box::new(stab.clone()));
        let (p, info) = s.at(i);
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);
        // stabilised -> source, backwards
        let m = st.transform(i, 1.0, 0.0).inverse();
        let v = m.apply([center(i)[0], center(i)[1], 1.0]);
        let (g, _) = blob(&p);
        let d = ((g[0] - v[0] / v[2]) * W as f64).hypot((g[1] - v[1] / v[2]) * H as f64);
        assert!(d < 1.0, "{i}: {d} px");
    }
    let _ = (std::fs::remove_file(place(&f)), std::fs::remove_file(pn_vision::stabilize::file(MEDIA, 0, &stab)));
}
#[test]
fn it_is_a_window_like_the_others() {
    let f = disc("props", MEDIA);
    let c = center(5);
    let (full, _) = Shot::new(&f).at(5);
    let (p, _) = Shot::new(&f).window(|w| w.invert = true).at(5);
    let worst = full.px.iter().zip(&p.px).map(|(a, b)| (a[0] + b[0] - 1.0).abs()).fold(0.0, f32::max);
    assert!(worst < 0.01, "inverted {worst}");
    let (p, _) = Shot::new(&f).window(|w| w.params.set_f(schemas::window(), "opacity", 0.5).unwrap()).at(5);
    let (px, py) = ((c[0] * W as f64) as usize, (c[1] * H as f64) as usize);
    assert!((p.at(px, py)[0] - 0.5).abs() < 0.01);
    let (p, _) = Shot::new(&f).window(|w| w.disabled = true).at(5);
    assert!(p.px.iter().all(|v| v[0] > 0.99), "a window that is off does not limit");
    // softness widens the edge and keeps its middle
    let soft = |s: f32| Shot::new(&f).window(|w| w.params.set(schemas::window(), "softness", [s; 4], None).unwrap()).at(5).0;
    let width = |p: &Pic| (0..W as usize).filter(|x| (0.1..0.9).contains(&p.at(*x, py)[0])).count() as f64 * 0.5 / H as f64;
    let (a, b) = (width(&soft(0.1)), width(&soft(0.2)));
    assert!((0.04..0.10).contains(&a) && (1.6..2.4).contains(&(b / a)), "{a} {b}");
    near(&soft(0.1), c, AREA, "softened");
    // with a rectangle: their common part, their union, one without the other
    let half = |op: MaskOp| {
        let mut s = Shot::new(&f);
        let mut r = Window { id: 800, kind: WindowType::Linear, op, ..Default::default() };
        r.params.set(schemas::window(), "center", [c[0] as f32 - 0.5, 0.5, 0.0, 0.0], None).unwrap();
        r.params.set(schemas::window(), "size", [0.5, 2.0, 0.0, 0.0], None).unwrap();
        r.params.set(schemas::window(), "softness", [0.0; 4], None).unwrap();
        s.w.push(r);
        blob(&s.at(5).0).1
    };
    let left = c[0] * 16.0 / 9.0;
    for (op, want) in [(MaskOp::Intersect, AREA * 0.5), (MaskOp::Subtract, AREA * 0.5), (MaskOp::Add, left + AREA * 0.5)] {
        assert!((half(op) / want - 1.0).abs() < 0.02, "{op:?}: {} {want}", half(op));
    }
    let _ = std::fs::remove_file(place(&f));
}
#[test]
fn a_mask_that_is_not_there_covers_nothing_and_says_so() {
    let f = disc("other", 1);
    for (path, word) in [(named("lost"), "made again"), (f.clone(), "other media")] {
        for invert in [false, true] {
            let (p, info) = Shot::new(&path).window(|w| w.invert = invert).at(5);
            assert!(info.warnings.iter().any(|w| w.contains(word)), "{word}: {:?}", info.warnings);
            assert!(p.px.iter().all(|v| v[0] < 0.01), "{word}");
        }
    }
    let (p, info) = Shot::new(&f).window(|w| w.outline = None).at(5);
    assert!(info.warnings.iter().any(|w| w.contains("no subject")) && p.px.iter().all(|v| v[0] < 0.01), "{:?}", info.warnings);
    // analysed, but the subject is not in the picture: nothing, and inverted everything
    let gone = disc("gone", MEDIA);
    for (invert, want) in [(false, 0.0), (true, 1.0)] {
        let (p, info) = Shot::new(&gone).window(|w| w.invert = invert).at(32);
        assert!(info.warnings.is_empty() && p.px.iter().all(|v| (v[0] - want).abs() < 0.01), "{:?}", info.warnings);
    }
    // beyond the frames that were analysed
    let g = disc("short", MEDIA);
    let (p, info) = Shot::new(&g).at(40);
    assert!(info.warnings.iter().any(|w| w.contains("covers frames 0 to 34")) && p.px.iter().all(|v| v[0] < 0.01), "{:?}", info.warnings);
    // written again: read again
    let (_, info) = Shot::new(&f).at(5);
    assert!(!info.warnings.is_empty());
    std::fs::copy(place(&g), place(&f)).unwrap();
    std::fs::File::open(place(&f)).unwrap().set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5)).unwrap();
    let (p, info) = Shot::new(&f).at(5);
    assert!(info.warnings.is_empty(), "{:?}", info.warnings);
    near(&p, center(5), AREA, "the new file");
    // more than a program can read
    let mut many = Shot::new(&g);
    for _ in 0..pn_render::mattes::MAX {
        many = many.add(&g, json!({}));
    }
    let (p, info) = many.at(5);
    assert!(info.warnings.iter().any(|w| w.contains(&format!("{} masks", pn_render::mattes::MAX))), "{:?}", info.warnings);
    near(&p, center(5), AREA, "the first ones");
    let _ = (std::fs::remove_file(place(&f)), std::fs::remove_file(place(&g)), std::fs::remove_file(place(&gone)));
}
#[test]
fn interpreter_specialised_shader_and_passes_agree() {
    let f = disc("jit", MEDIA);
    let shot = |blur: f32, key: bool| {
        let mut s = Shot::new(&f).window(|w| w.params.set(schemas::window(), "softness", [0.05; 4], None).unwrap());
        s.node = json!({"exposure": 1.0, "saturation": 0.5, "blur": blur, "key_blur": blur * 0.001});
        s.o.key = s.o.key.filter(|_| key);
        s
    };
    let draw = |r: &Renderer, s: Shot, exact: bool| {
        let o = RenderOpts { exact, ..s.o.clone() };
        let (p, q) = s.project();
        let plan = Plan::build(&p, &q, q.rate.from_frame(9), &o);
        let pic = scene_frame(Scene::Vista, W as usize, H as usize);
        let rate = q.rate;
        let pic = Pic::from_fn(W as usize, H as usize, |x, y, _, _| {
            let _ = &pic;
            [0.2 + 0.1 * x, 0.2 + 0.3 * y, 0.4, 1.0]
        });
        let t = gpu().main.texture(o.w, o.h, fmt::RGBA16F);
        let mut cmd = gpu().main.cmd("t");
        let info = r.render(&mut cmd, &plan, &move |n: &Need| Some(frame_idx(&pic, rate.to_frame(n.about()))), &t, &gpu().main).unwrap();
        cmd.commit().wait().unwrap();
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);
        (Pic::from_image(&read_image(&gpu().main, &t, "rec709").unwrap()), info.jit)
    };
    for blur in [0.0, 0.02] {
        let r = Renderer::new().unwrap();
        let (a, jit) = draw(&r, shot(blur, false), false);
        assert!(!jit);
        let (b, jit) = draw(&Renderer::new().unwrap(), shot(blur, false), true);
        assert!(jit && max_diff(&a, &b) < 2e-3, "{blur}: {}", max_diff(&a, &b));
    }
    // the same key whether the node needs passes or not
    let (a, b) = (draw(&Renderer::new().unwrap(), shot(0.0, true), true).0, draw(&Renderer::new().unwrap(), shot(0.02, true), true).0);
    assert!(psnr(&a, &b) > 40.0, "{}", psnr(&a, &b));
    let _ = std::fs::remove_file(place(&f));
}
/// color-object-mask, matte finesse: what the key of a qualifier has is there for the mask of an outline too, before its softness, and is exact.
#[test]
fn finesse_of_an_outline() {
    let f = disc("finesse", MEDIA);
    let at = |v: Value| Shot::new(&f).window(|w| v.as_object().unwrap().iter().for_each(|(k, x)| w.params.set_json(schemas::window(), k, x, None).unwrap())).at(7);
    let area = |r: f64| std::f64::consts::PI * r * r;
    let (plain, info) = at(json!({}));
    // grown and shrunk by as many pixels of the timeline as it says
    for d in [6.0, -6.0, 12.0] {
        let (p, _) = at(json!({"matte_grow": d}));
        let (g, a) = blob(&p);
        let r = (a / std::f64::consts::PI).sqrt();
        assert!(((r - R) * H as f64 - d).abs() < 0.8, "{d}: the radius is {:.2} px more", (r - R) * H as f64);
        assert!(((g[0] - center(7)[0]) * W as f64).hypot((g[1] - center(7)[1]) * H as f64) < 0.5);
    }
    // blurred: as much of it, and a wider edge
    let row = (center(7)[1] * H as f64) as usize;
    let edge = |p: &Pic| (0..W as usize).filter(|x| (0.05..0.95).contains(&p.px[row * W as usize + x][0])).count();
    let (p, _) = at(json!({"matte_clean": [0, 0, 1, 16]}));
    assert!((blob(&p).1 / AREA - 1.0).abs() < 0.02 && edge(&p) > edge(&plain) * 3, "{} {}", edge(&p), edge(&plain));
    // of that the lower half goes: what is left is smaller; a clip at the top makes it whole sooner
    let (cut, _) = at(json!({"matte_clean": [0, 0, 1, 16], "matte_clip": [0.5, 1]}));
    let (more, _) = at(json!({"matte_clean": [0, 0, 1, 16], "matte_clip": [0, 0.5]}));
    let r = |p: &Pic| (blob(p).1 / std::f64::consts::PI).sqrt();
    assert!(r(&cut) < r(&p) - 0.005 && r(&more) > r(&p) + 0.005, "{} {} {}", r(&cut), r(&p), r(&more));
    // clean levels: what is nearly out is out, what is nearly in is in; the edge is as sharp as can be
    let (hard, _) = at(json!({"matte_clean": [0, 0.45, 0.55, 0]}));
    assert!(edge(&hard) <= edge(&plain) && (blob(&hard).1 / AREA - 1.0).abs() < 0.03, "{} {}", edge(&hard), edge(&plain));
    // in and out ratio moves the edge of what is blurred
    let (inn, _) = at(json!({"matte_clean": [0, 0, 1, 16], "matte_inout": 0.5}));
    assert!((r(&inn) - r(&p)).abs() > 0.004, "{} {}", r(&inn), r(&p));
    // it comes before the softness of the window, and all of it is as the order says: grown, then soft
    let (soft, _) = at(json!({"matte_grow": 6, "softness": [0.05, 0.05, 0, 0]}));
    assert!((blob(&soft).1 / area(R + 6.0 / H as f64) - 1.0).abs() < 0.03 && edge(&soft) > edge(&plain) * 2);
    // specks go: one of two pixels beside the disc, not the disc
    let speck = {
        let (w, h) = (320u32, 180u32);
        let mut t = MaskTrack::new(MEDIA, 0, Subject::Objects, 1, 0, w, h);
        for i in 0..30 {
            let c = center(i);
            let v = (0..w * h).map(|k| {
                let (x, y) = (((k % w) as f64 + 0.5) / h as f64, ((k / w) as f64 + 0.5) / h as f64);
                let dot = k % w == 260 && k / w == 30;
                let d = (x - c[0] * 16.0 / 9.0).hypot(y - c[1]);
                if dot { 255 } else { (((R - d) * h as f64 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8 }
            }).collect();
            t.push(&Mask { w, h, v });
        }
        let o = named("speck");
        t.keep(&o).unwrap();
        o
    };
    let dot = |p: &Pic| (60..62).flat_map(|y| (520..522).map(move |x| p.px[y * W as usize + x][0])).fold(0.0, f32::max);
    let (dirty, _) = Shot::new(&speck).at(7);
    let (clean, _) = Shot::new(&speck).window(|w| w.params.set_json(schemas::window(), "matte_clean", &json!([100, 0, 1, 0]), None).unwrap()).at(7);
    assert!(dot(&dirty) > 0.2 && dot(&clean) < 0.05 && (blob(&clean).1 / AREA - 1.0).abs() < 0.06, "{} {} {}", dot(&dirty), dot(&clean), blob(&clean).1 / AREA);
    // what nobody asked for costs nothing
    let (again, i2) = at(json!({"matte_grow": 0, "matte_clean": [0, 0, 1, 0], "matte_clip": [0, 1]}));
    assert!(again.px == plain.px && i2.passes == info.passes);
    let (_, i3) = at(json!({"matte_grow": 6}));
    assert!(i3.passes >= info.passes);
}
/// color-object-mask, paint fix: strokes over the mask, in one frame, or in many, where they go along with it.
#[test]
fn strokes_over_a_mask() {
    let f = disc("strokes", MEDIA);
    let stroke = |erase: bool, frame: i64, span: [i64; 2], p: Vec<[f64; 2]>, radius: f32| MaskStroke { erase, radius, soft: 0.0, frame, first: span[0], last: span[1], points: p.iter().map(|p| p.map(|v| v as f32)).collect(), ..Default::default() };
    let at = |s: Vec<MaskStroke>, i: i64| Shot::new(&f).window(|w| w.paint = s.into_iter().map(Arc::new).collect()).at(i).0;
    let px = |p: &Pic, c: [f64; 2]| p.px[(c[1] * H as f64) as usize * W as usize + (c[0] * W as f64) as usize][0];
    // a dot beside it, in one frame alone
    let dot = [0.8, 0.8];
    let add = stroke(false, 7, [7, 7], vec![dot], 0.05);
    let (p, q) = (at(vec![add.clone()], 7), at(vec![add.clone()], 8));
    assert!(px(&p, dot) > 0.99 && px(&q, dot) < 0.01);
    let a = blob(&p).1 - AREA;
    assert!((a / (std::f64::consts::PI * 0.05 * 0.05) - 1.0).abs() < 0.04, "a disc of the brush: {a}");
    // a line is a line
    let line = at(vec![stroke(false, 7, [7, 7], vec![[0.7, 0.8], [0.9, 0.8]], 0.02)], 7);
    assert!(px(&line, [0.72, 0.8]) > 0.99 && px(&line, [0.8, 0.8]) > 0.99 && px(&line, [0.8, 0.86]) < 0.01 && px(&line, [0.66, 0.8]) < 0.01);
    // and taken away, in the order in which they were painted
    let c = center(7);
    let rub = stroke(true, 7, [7, 7], vec![c], 0.06);
    assert!(px(&at(vec![rub.clone()], 7), c) < 0.01);
    assert!(px(&at(vec![rub.clone(), stroke(false, 7, [7, 7], vec![c], 0.06)], 7), c) > 0.99);
    assert!(px(&at(vec![stroke(false, 7, [7, 7], vec![c], 0.06), rub], 7), c) < 0.01);
    // through many frames it goes along with the disc: where it is from its middle, it stays
    let beside = [c[0] - 0.12, c[1] - 0.02];
    let along = stroke(false, 7, [3, 25], vec![beside], 0.04);
    for i in [3, 7, 16, 25] {
        let at_i = [center(i)[0] - 0.12, center(i)[1] - 0.02];
        let p = at(vec![along.clone()], i);
        assert!(px(&p, at_i) > 0.99, "frame {i}");
        if i == 25 {
            assert!(px(&p, beside) < 0.01, "it is not where it was painted");
        }
    }
    for i in [2, 26] {
        assert!((blob(&at(vec![along.clone()], i)).1 / AREA - 1.0).abs() < 0.02, "frame {i} is as it was found");
    }
    // a soft rim
    let soft = MaskStroke { soft: 1.0, ..add };
    let p = at(vec![soft], 7);
    let half = px(&p, [dot[0] + 0.025 * 9.0 / 16.0, dot[1]]);
    assert!((half - 0.5).abs() < 0.08, "half way out it is half there: {half}");
    // where nothing was found at all it is what is there (frames 30 to 34 have no mask)
    let p = at(vec![stroke(false, 32, [32, 32], vec![dot], 0.05)], 32);
    assert!(px(&p, dot) > 0.99 && (blob(&p).1 / (std::f64::consts::PI * 0.05 * 0.05) - 1.0).abs() < 0.04);
}
