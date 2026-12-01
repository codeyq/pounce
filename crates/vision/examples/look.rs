//! Pictures to check results by eye: `cargo run --release -p pn-vision --example look -- <output folder>`
#[path = "../tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_base::FrameRate;
use pn_vision::camera::*;
use pn_vision::cloud::*;
use pn_vision::geom::*;
use pn_vision::image::*;
use pn_vision::reframe::{self, ReframeOptions, ReframePath, Sighting};
use pn_vision::stabilize::*;
use pn_vision::synth::*;
use pn_vision::track::{Dof, PointState};
use std::path::Path;
use std::sync::Arc;

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}
impl Canvas {
    fn dot(&mut self, p: P2, r: f64, c: [u8; 3]) {
        for y in (p[1] - r).floor() as i64..=(p[1] + r).ceil() as i64 {
            for x in (p[0] - r).floor() as i64..=(p[0] + r).ceil() as i64 {
                if x >= 0
                    && y >= 0
                    && (x as usize) < self.w
                    && (y as usize) < self.h
                    && (x as f64 + 0.5 - p[0]).hypot(y as f64 + 0.5 - p[1]) <= r
                {
                    let o = (y as usize * self.w + x as usize) * 3;
                    self.px[o..o + 3].copy_from_slice(&c);
                }
            }
        }
    }
    fn line(&mut self, a: P2, b: P2, c: [u8; 3]) {
        let n = dist(a, b).ceil().max(1.0);
        for i in 0..=n as usize {
            let t = i as f64 / n;
            self.dot([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], 1.2, c);
        }
    }
    fn loop_(&mut self, p: &[P2], c: [u8; 3]) {
        (0..p.len()).for_each(|i| self.line(p[i], p[(i + 1) % p.len()], c))
    }
    fn save(&self, dir: &Path, name: &str) {
        std::fs::write(dir.join(name), png(self.w, self.h, &self.px)).expect("write picture");
        println!("{}", dir.join(name).display());
    }
}
fn canvas(g: &Gray) -> Canvas {
    Canvas { w: g.w, h: g.h, px: rgb_of(g) }
}
fn pyr(s: &Scene, t: f64) -> Arc<Pyramid> {
    Arc::new(Pyramid::build(s.frame(t), 5))
}

fn tracking(dir: &Path) {
    let (tex, other) = (Texture::new(202), Texture::new(203));
    let c = [480.0, 270.0];
    let truth = move |t: f64| {
        Pose {
            pos: [60.0 * (t * 0.09).sin(), 30.0 * (t * 0.13).sin()],
            scale: 1.0 + 0.25 * (t * 0.11).sin(),
            rotation: 0.35 * (t * 0.07).sin(),
            shear: [0.1 * (t * 0.05).sin(), 0.0],
            persp: [3e-4 * (t * 0.06).sin(), 2e-4 * (t * 0.1).sin()],
        }
        .matrix(c)
    };
    let board =
        Layer::new(&other, |t| translation([-330.0 + 34.0 * t, 0.0])).shaped(vec![[0.0, 0.0], [150.0, 0.0], [150.0, 540.0], [0.0, 540.0]]);
    let s = Scene::new(960, 540, vec![board, Layer::new(&tex, truth)]).noise(0.006);
    let region = Region::Rect { center: [0.5, 0.5], size: [0.16, 0.22], rotation: 0.1 };
    let mut t = CloudTracker::new(pyr(&s, 0.0), 0, &region, &TrackOptions { dof: Dof::PERSPECTIVE, ..Default::default() }).expect("track");
    for i in 1..30 {
        let g = pyr(&s, i as f64);
        let p = t.step(i, g.clone());
        if [6, 16, 28].contains(&i) {
            let mut v = canvas(&g.levels[0]);
            let m = unit_to_px(&Mat3(p.matrix), 960.0, 540.0);
            let quad = region.outline_px(960.0, 540.0);
            v.loop_(&quad.iter().map(|q| apply(&truth(i as f64), *q)).collect::<Vec<_>>(), [255, 60, 60]);
            v.loop_(&quad.iter().map(|q| apply(&m, *q)).collect::<Vec<_>>(), [60, 255, 90]);
            for q in t.points() {
                let color = match q.state {
                    PointState::Inlier => [60, 220, 255],
                    PointState::Outlier => [255, 200, 40],
                    PointState::Missing => [255, 40, 160],
                };
                v.dot([q.p[0] * 960.0, q.p[1] * 540.0], 2.2, color);
            }
            v.save(dir, &format!("look_track_{i:02}.png"));
        }
    }
}
fn stabilization(dir: &Path) {
    let tex = Texture::new(206);
    let (x, y, r) = (shake(21, 0.05, 0.25), shake(22, 0.05, 0.25), shake(23, 0.05, 0.2));
    let f = move |t: f64| about([480.0, 270.0], 1.0, 0.012 * r(t), [9.0 * x(t), 8.0 * y(t)]);
    let s = Scene::new(960, 540, vec![Layer::new(&tex, f)]).noise(0.004);
    let frames: Vec<Gray> = (0..60).map(|i| s.frame(i as f64)).collect();
    let mut t = CameraTracker::new(0, Arc::new(Pyramid::build(frames[0].clone(), 5)), CameraOptions { size: 960, ..Default::default() });
    for g in &frames[1..] {
        t.step(Arc::new(Pyramid::build(g.clone(), 5)));
    }
    let st = Stabilization::new(1, 0, FrameRate::new(30, 1), t.finish(), Settings { lock: true, max_zoom: 1.25, ..Default::default() })
        .expect("stabilize");
    // the mean of all frames: sharp only when the picture stands still
    for (name, on) in [("look_mean_shaky.png", false), ("look_mean_stabilized.png", true)] {
        let g = Gray::from_fn(960, 540, |px, py| {
            (0..60)
                .map(|i| {
                    let m = if on { st.transform_at(i as i64) } else { Mat3::ID };
                    let p = apply(&m, [px / 960.0, py / 540.0]);
                    let (u, v) = (p[0] * 960.0 - 0.5, p[1] * 540.0 - 0.5);
                    let (iu, iv) = (u.floor(), v.floor());
                    let (fu, fv) = (u - iu, v - iv);
                    let a = |dx: i64, dy: i64| frames[i].at(iu as i64 + dx, iv as i64 + dy) as f64;
                    (a(0, 0) * (1.0 - fu) + a(1, 0) * fu) * (1.0 - fv) + (a(0, 1) * (1.0 - fu) + a(1, 1) * fu) * fv
                })
                .sum::<f64>()
                / 60.0
        });
        canvas(&g).save(dir, name);
    }
}
fn reframing(dir: &Path) {
    let place = |i: usize| [0.14 + 0.72 * i as f32 / 99.0, 0.42];
    let shot = |i: usize| portrait(640, 360, &[Place { who: Person::cast(1), head: place(i), size: 0.12 }], 1.0);
    let seen: Vec<Sighting> =
        (0..100).step_by(11).map(|i| Sighting { frame: i as i64, interests: reframe::look(&shot(i)).expect("look") }).collect();
    let p = ReframePath::plan(&seen, 0, 99, &[], 16.0 / 9.0, &ReframeOptions::default()).expect("plan");
    println!("subject kept in {:.0} % of the frames", p.kept() * 100.0);
    for i in [0usize, 33, 66, 99] {
        let pic = shot(i);
        let mut v = Canvas { w: 640, h: 360, px: pic.rgb() };
        let c = p.at(i as i64).expect("crop");
        let (x0, x1) = ((c.center[0] - c.width * 0.5) * 640.0, (c.center[0] + c.width * 0.5) * 640.0);
        v.loop_(&[[x0, 1.0], [x1, 1.0], [x1, 358.0], [x0, 358.0]], [255, 180, 40]);
        v.save(dir, &format!("look_reframe_{i:02}.png"));
    }
}
fn main() {
    let Some(d) = std::env::args().nth(1) else {
        eprintln!("usage: look <output folder>");
        std::process::exit(2)
    };
    let dir = Path::new(&d);
    std::fs::create_dir_all(dir).expect("create folder");
    tracking(dir);
    stabilization(dir);
    reframing(dir);
}
