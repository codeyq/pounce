//! T1 of V-6, round 9: the size of a timeline changes, and the film in it looks the same. The same in every place where clips meet another frame:
//! settings, parameters, paste, attributes, compounds that are taken apart, stills.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::Image;
use pn_model::params::ParamSchema;
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn room(n: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/size").join(format!("{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn call(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    call(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// A picture that tells where each of its points is: two ramps, a frame, a dot off the middle.
fn png(p: &Path, w: usize, h: usize, tint: f32) {
    let px = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            let edge = x < 0.03 || y < 0.03 || x > 0.97 || y > 0.97;
            let dot = (x - 0.7).hypot((y - 0.3) * h as f32 / w as f32) < 0.08;
            if edge { [0.9, 0.9, tint, 1.0] } else if dot { [0.05, 0.1, 0.1, 1.0] } else { [0.15 + 0.6 * x, 0.15 + 0.6 * y, tint, 1.0] }
        })
        .collect();
    let i = Image { w: w as u32, h: h as u32, px, color_space: "srgb".into() };
    std::fs::write(p, pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap()
}
struct Rng(u64);
impl Rng {
    fn n(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % n
    }
    fn f(&mut self, a: f64, b: f64) -> f32 {
        (a + (b - a) * self.n(1 << 20) as f64 / (1u64 << 20) as f64) as f32
    }
    fn one(&mut self, n: u64) -> bool {
        self.n(n) == 0
    }
    fn of<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.n(v.len() as u64) as usize]
    }
}
/// Pictures of several shapes in a pool; the project has one empty timeline of a size.
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    media: Vec<Id>,
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    fn new(n: &str, (w, h): (u32, u32)) -> Rig {
        let _home = Home::new();
        let dir = room(n);
        for (n, w, h, t) in [("wide.png", 800, 450, 0.2), ("four.png", 640, 480, 0.6), ("tall.png", 270, 480, 0.8), ("scope.png", 956, 400, 0.4)] {
            png(&dir.join(n), w, h, t)
        }
        let app = App::new(Engine::new());
        app.allow("all").unwrap();
        ok(&app, "project", json!({"op": "new", "name": "film", "rate": "25", "discard": true}));
        let all: Vec<PathBuf> = ["wide.png", "four.png", "tall.png", "scope.png"].iter().map(|n| dir.join(n)).collect();
        let o = ok(&app, "media_import", json!({"paths": all}));
        assert_eq!(o["imported"].as_array().unwrap().len(), 4, "{o}");
        let mut media: Vec<(String, Id)> = app.project().media.values().map(|m| (m.name.clone(), m.id)).collect();
        media.sort_by_key(|m| ["wide.png", "four.png", "tall.png", "scope.png"].iter().position(|n| *n == m.0));
        ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [w, h]}));
        Rig { app, dir, media: media.into_iter().map(|m| m.1).collect(), _home }
    }
    fn seq(&self) -> Id {
        self.app.project().active_sequence
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        ok(&self.app, tool, a)
    }
    fn edit(&self, f: impl FnOnce(&mut Project)) {
        self.app
            .engine
            .doc
            .edit("scene", "", |p| {
                f(p);
                Ok(())
            })
            .unwrap();
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.app.project().sequences.values().find_map(|s| s.clip(id).cloned()).unwrap_or_else(|| panic!("clip {id}"))
    }
    fn v(&self, id: Id, param: &str) -> [f32; 4] {
        self.clip(id).video.value(schemas::clip_video(), param, Time::ZERO)
    }
    fn resize(&self, w: u32, h: u32) -> Value {
        self.ok("param_set", json!({"target": format!("timeline:{}", self.seq()), "values": {"size": [w, h]}}))
    }
    fn shot(&self, seq: Id, secs: f64, w: u32, h: u32) -> Image {
        self.shot_of(seq, secs, w, h, None)
    }
    /// At the size of the timeline, then 320 x 180: the picture of a compound clip is made in pixels of its own timeline.
    fn whole(&self, seq: Id, secs: f64) -> Image {
        let s = self.app.project().seq(seq).unwrap().clone();
        let i = self.shot(seq, secs, s.width, s.height);
        let k = (i.w / 320) as usize;
        assert!(i.w as usize == 320 * k && i.h as usize == 180 * k, "{} x {}", i.w, i.h);
        let at = |x: usize, y: usize| {
            let mut v = [0.0f32; 4];
            for j in 0..k * k {
                let p = i.px[(y * k + j / k) * i.w as usize + x * k + j % k];
                (0..4).for_each(|c| v[c] += p[c].clamp(0.0, 1.0) / (k * k) as f32)
            }
            v
        };
        Image { w: 320, h: 180, px: (0..320 * 180).map(|n| at(n % 320, n / 320)).collect(), color_space: i.color_space.clone() }
    }
    /// Of one clip alone.
    fn shot_of(&self, seq: Id, secs: f64, w: u32, h: u32, only: Option<Id>) -> Image {
        let s = self.app.project().seq(seq).unwrap().clone();
        pn_gpu::autorelease(|| {
            for _ in 0..40 {
                let o = RenderOpts { quality: Quality::High, exact: true, only, ..RenderOpts::new(w, h) };
                let (img, info) = self.app.engine.render_frame_info(&s, Time::from_secs(secs), &o).unwrap();
                if info.complete {
                    return img;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            panic!("the picture is never complete")
        })
    }
    /// A still on V1, `n` clips in all get the parameters in turn.
    fn place(&self, media: usize, track: &str, video: &[(&str, [f32; 4])]) -> Id {
        let o = self.ok("place", json!({"source": {"media": format!("media:{}", self.media[media]), "duration": "2s"}, "track": track, "at": "0s", "mode": "overwrite"}));
        let id: Id = o["video"][0].as_str().unwrap_or_else(|| panic!("{o}")).trim_start_matches("clip:").parse().unwrap();
        self.edit(|p| {
            let s = p.active_sequence;
            let c = p.clip_mut(s, id).unwrap();
            video.iter().for_each(|(k, v)| c.video.set(schemas::clip_video(), k, *v, None).unwrap())
        });
        id
    }
}
/// (mean, share of components that differ by more than 10 of 255)
fn differ(a: &Image, b: &Image) -> (f64, f64) {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let d: Vec<f64> = a.px.iter().zip(&b.px).flat_map(|(x, y)| (0..3).map(|c| (x[c].clamp(0.0, 1.0) - y[c].clamp(0.0, 1.0)).abs() as f64).collect::<Vec<_>>()).collect();
    (d.iter().sum::<f64>() / d.len() as f64, d.iter().filter(|x| **x > 10.0 / 255.0).count() as f64 / d.len() as f64)
}
#[track_caller]
fn alike(what: &str, a: &Image, b: &Image) {
    let (m, far) = differ(a, b);
    assert!(m < 0.6 / 255.0 && far < 0.004, "{what}: mean {:.2} of 255, {:.2} % differ", m * 255.0, far * 100.0);
}
fn at(n: f32) -> [f32; 4] {
    [n, 0.0, 0.0, 0.0]
}

/// As the reviewer found it.
#[test]
fn a_picture_in_a_picture_stays_in_its_corner() {
    for way in ["param_set", "project_settings", "batch"] {
        let r = Rig::new(&format!("pip-{way}"), (3840, 2160));
        r.place(0, "V1", &[]);
        let pip = r.place(0, "V2", &[("zoom", [0.3, 0.3, 0.0, 0.0]), ("position", [1200.0, -600.0, 0.0, 0.0]), ("crop", [400.0, 0.0, 100.0, 0.0]), ("anchor", [300.0, 100.0, 0.0, 0.0]), ("rotation", at(20.0))]);
        let before = r.shot(r.seq(), 0.5, 480, 270);
        let p = r.app.project();
        let (t, h) = (format!("timeline:{}", r.seq()), r.app.engine.doc.history().len());
        let o = match way {
            "param_set" => r.resize(1920, 1080),
            "project_settings" => r.ok("project_settings", json!({"op": "set", "values": {"timeline_size": [1920, 1080]}})),
            _ => r.ok("batch", json!({"ops": [{"tool": "param_set", "args": {"target": t, "values": {"size": [1280, 720]}}}, {"tool": "param_set", "args": {"target": t, "values": {"size": [1920, 1080]}}}]})),
        };
        assert_eq!((r.v(pip, "position"), r.v(pip, "anchor"), r.v(pip, "crop"), r.v(pip, "zoom")), ([600.0, -300.0, 0.0, 0.0], [150.0, 50.0, 0.0, 0.0], [200.0, 0.0, 50.0, 0.0], [0.3, 0.3, 0.0, 0.0]), "{way}");
        alike(way, &before, &r.shot(r.seq(), 0.5, 480, 270));
        if way != "batch" {
            assert_eq!(o["followed"]["clips"], 1, "{way}: {o}");
            assert!(o["followed"]["left"].as_array().is_none_or(|l| l.is_empty()), "{way}: {o}");
        } else {
            assert!(o.to_string().contains("\"followed\""), "{o}");
        }
        // one step
        assert_eq!(r.app.engine.doc.history().len(), h + 1);
        r.ok("history", json!({"op": "undo"}));
        assert!(*r.app.project() == *p, "{way}: undo");
        r.ok("history", json!({"op": "redo"}));
        assert_eq!(r.v(pip, "position"), [600.0, -300.0, 0.0, 0.0]);
        // a rehearsal says the same and changes nothing
        if way == "param_set" {
            let p = r.app.project();
            let o = r.ok("param_set", json!({"target": t, "values": {"size": [960, 540]}, "dry_run": true}));
            assert_eq!(o["followed"]["clips"], 1, "{o}");
            assert!(*r.app.project() == *p);
            // what does not change the size moves nothing
            let o = r.ok("param_set", json!({"target": t, "values": {"size": [1920, 1080]}}));
            assert!(o["followed"].is_null() && r.v(pip, "position") == [600.0, -300.0, 0.0, 0.0], "{o}");
            let o = r.ok("param_set", json!({"target": t, "values": {"rate": "30"}}));
            assert!(o["followed"].is_null() && r.v(pip, "position") == [600.0, -300.0, 0.0, 0.0], "{o}");
        }
    }
}

// ------------------------------------------------------------------ at random
const PX1080: &[(&str, &[(&str, f64, f64)])] = &[
    ("gaussian_blur", &[("radius", 2.0, 60.0)]),
    ("directional_blur", &[("length", 5.0, 100.0)]),
    ("drop_shadow", &[("distance", 5.0, 90.0), ("blur", 2.0, 40.0)]),
    ("border", &[("width", 4.0, 60.0), ("radius", 0.0, 80.0), ("softness", 0.0, 30.0)]),
    ("shape_mask", &[("feather", 2.0, 80.0)]),
    ("mosaic", &[("size", 20.0, 80.0)]),
    ("glow", &[("radius", 10.0, 90.0)]),
    ("corner_pin", &[]),
    ("chromatic_aberration", &[("amount", -30.0, 30.0)]),
    ("tilt_shift", &[("radius", 5.0, 60.0)]),
    ("lens_blur", &[("radius", 5.0, 40.0), ("width", 0.1, 0.4), ("feather", 0.1, 0.4)]),
    ("zoom_blur", &[]),
    ("kaleidoscope", &[]),
    ("vignette", &[]),
];
fn effect(p: &mut Project, g: &mut Rng, masks: bool) -> Effect {
    let (kind, sizes) = loop {
        let x = g.of(PX1080);
        if masks || !["vignette", "kaleidoscope", "zoom_blur"].contains(&x.0) {
            break x;
        }
    };
    let s = schemas::video_fx(kind).unwrap();
    let mut e = Effect::new(p.new_id(), kind);
    for (id, a, b) in sizes {
        e.params.set(s, id, at(g.f(*a, *b)), None).unwrap()
    }
    if s.def("center").is_some() {
        e.params.set(s, "center", [g.f(0.3, 0.7), g.f(0.3, 0.7), 0.0, 0.0], None).unwrap();
    }
    match kind {
        "shape_mask" => {
            e.params.set(s, "shape", at(g.n(2) as f32), None).unwrap();
            e.params.set(s, "size", [g.f(0.2, 0.6), g.f(0.2, 0.6), 0.0, 0.0], None).unwrap();
            e.params.set(s, "rotation", at(g.f(0.0, 90.0)), None).unwrap()
        }
        "mosaic" => {
            e.params.set(s, "region", at(1.0 + g.n(2) as f32), None).unwrap();
            e.params.set(s, "region_size", [g.f(0.1, 0.3), g.f(0.1, 0.3), 0.0, 0.0], None).unwrap()
        }
        "lens_blur" => e.params.set(s, "focus", at(1.0 + g.n(2) as f32), None).unwrap(),
        "corner_pin" => {
            e.params.set(s, "top_left", [g.f(0.0, 0.2), g.f(0.0, 0.2), 0.0, 0.0], None).unwrap();
            e.params.set(s, "bottom_right", [g.f(0.8, 1.0), g.f(0.8, 1.0), 0.0, 0.0], None).unwrap()
        }
        _ => {}
    }
    if g.one(3) {
        // an outline that it is limited to
        let q = |g: &mut Rng, x: (f64, f64), y: (f64, f64)| vector::VPoint { feather: [g.f(0.0, 30.0), g.f(0.0, 60.0)], ..vector::VPoint::corner(g.f(x.0, x.1), g.f(y.0, y.1)) };
        let (low, high) = ((0.1, 0.4), (0.6, 0.9));
        let state = |g: &mut Rng, t: f64| vector::VState { t: Time::from_secs(t), points: vec![q(g, low, low), q(g, high, low), q(g, high, high), q(g, low, high)], ..Default::default() };
        let states = if g.one(2) { vec![state(g, 0.0), state(g, 2.0)] } else { vec![state(g, 0.0)] };
        e.masks.push(Arc::new(vector::VShape { id: p.new_id(), states, invert: g.one(2), ..Default::default() }));
        if g.one(2) {
            e.mask_params.set(schemas::window(), "track_pos", [g.f(-0.1, 0.1), g.f(-0.1, 0.1), 0.0, 0.0], None).unwrap()
        }
    }
    e
}
fn window(p: &mut Project, g: &mut Rng) -> Window {
    let s = schemas::window();
    let mut w = Window { id: p.new_id(), kind: g.of(&[WindowType::Circle, WindowType::Linear, WindowType::Polygon, WindowType::Gradient]), ..Default::default() };
    w.params.set(s, "center", [g.f(0.2, 0.8), g.f(0.2, 0.8), 0.0, 0.0], None).unwrap();
    w.params.set(s, "size", [g.f(0.1, 0.3), g.f(0.1, 0.3), 0.0, 0.0], None).unwrap();
    w.params.set(s, "softness", [g.f(0.02, 0.3); 4], None).unwrap();
    w.params.set(s, "rotation", at(g.f(-60.0, 60.0)), None).unwrap();
    if g.one(2) {
        for (t, x) in [(0.0, 0.0), (2.0, 0.15)] {
            w.params.add_key(s, "track_pos", Keyframe::vec(Time::from_secs(t), [x, -x * 0.5, 0.0, 0.0])).unwrap()
        }
    }
    if w.kind == WindowType::Polygon {
        w.points = vec![[g.f(0.1, 0.4), g.f(0.1, 0.4)], [g.f(0.6, 0.9), g.f(0.1, 0.4)], [g.f(0.6, 0.9), g.f(0.6, 0.9)], [g.f(0.1, 0.4), g.f(0.6, 0.9)]]
    }
    w
}
fn grade(p: &mut Project, g: &mut Rng, w: u32) -> Grade {
    let s = schemas::node();
    // as long as these lengths are for a frame of 3840, they are within their limits
    let px = |v: f32| v * w as f32 / 3840.0;
    let mut n = Node { id: p.new_id(), ..Default::default() };
    n.params.set(s, "exposure", at(g.f(0.5, 1.5)), None).unwrap();
    n.params.set(s, "blur", at(if g.one(2) { px(g.f(20.0, 190.0)) } else { 0.0 }), None).unwrap();
    if g.one(3) {
        n.params.set(s, "sharpen", at(200.0), None).unwrap();
        if g.one(2) {
            n.params.set(s, "sharpen_radius", at(px(g.f(6.0, 19.0)).max(0.2)), None).unwrap()
        }
    }
    if g.one(3) {
        n.params.set(s, "key_blur", at(px(g.f(20.0, 190.0))), None).unwrap()
    }
    if g.one(2) {
        n.windows.push(window(p, g));
    }
    Grade { output: n.id, nodes: vec![n], ..Default::default() }
}
/// Parameters of a clip in a frame: everything that has a place or a size in pixels, still or keyed.
fn dress(p: &mut Project, g: &mut Rng, c: &mut Clip, (w, h): (u32, u32), central: bool) {
    let s = schemas::clip_video();
    let (w, h) = (w as f64, h as f64);
    let set = |c: &mut Clip, id: &str, v: [f32; 4]| c.video.set(s, id, v, None).unwrap();
    let keyed = |c: &mut Clip, id: &str, g: &mut Rng, f: &dyn Fn(&mut Rng) -> [f32; 4]| {
        for t in [0.0, 0.7, 1.6] {
            let i = g.of(&[Interp::Linear, Interp::Bezier, Interp::Hold]);
            c.video.add_key(s, id, Keyframe::vec(Time::from_secs(t), f(g)).with(i)).unwrap()
        }
    };
    if !central {
        let place = |g: &mut Rng| [g.f(-0.4 * w, 0.4 * w), g.f(-0.4 * h, 0.4 * h), 0.0, 0.0];
        match g.n(3) {
            0 => {}
            1 => set(c, "position", place(g)),
            _ => keyed(c, "position", g, &place),
        }
        if g.one(2) {
            let z = g.f(0.2, 0.9);
            set(c, "zoom", [z, z * g.f(0.8, 1.2), 0.0, 0.0])
        } else if g.one(3) {
            keyed(c, "zoom", g, &|g| [g.f(0.3, 1.2), g.f(0.3, 1.2), 0.0, 0.0])
        }
        if g.one(2) {
            set(c, "rotation", at(g.f(-90.0, 90.0)))
        }
        if g.one(3) {
            set(c, "pitch", at(g.f(-40.0, 40.0)));
            set(c, "yaw", at(g.f(-40.0, 40.0)))
        }
        if g.one(4) {
            set(c, "flip_h", at(1.0))
        }
        match g.n(4) {
            0 => set(c, "anchor", [g.f(-0.3 * w, 0.3 * w), g.f(-0.3 * h, 0.3 * h), 0.0, 0.0]),
            1 => keyed(c, "anchor", g, &|g| [g.f(-0.2 * w, 0.2 * w), g.f(-0.2 * h, 0.2 * h), 0.0, 0.0]),
            _ => {}
        }
    }
    let crop = |g: &mut Rng| [g.f(0.0, 0.2 * w), g.f(0.0, 0.2 * w), g.f(0.0, 0.2 * h), g.f(0.0, 0.2 * h)];
    match g.n(4) {
        0 => set(c, "crop", crop(g)),
        1 => keyed(c, "crop", g, &crop),
        _ => {}
    }
    // (a picture that covers the frame has no soft edges, whatever is set)
    if g.one(3) && (!central || !c.video.is_default("crop")) {
        set(c, "crop_soft", at(g.f(0.005 * w, 0.05 * w)))
    }
    set(c, "fit", at(if central { 0.0 } else { g.n(4) as f32 }));
    if g.one(4) {
        c.video.set_off(s, "position", true).unwrap()
    }
    if central && g.one(2) {
        // what is around the picture is inside of the frame
        let s = schemas::video_fx("shape_mask").unwrap();
        let mut e = Effect::new(p.new_id(), "shape_mask");
        e.params.set(s, "shape", at(g.n(2) as f32), None).unwrap();
        e.params.set(s, "center", [g.f(0.42, 0.58), g.f(0.42, 0.58), 0.0, 0.0], None).unwrap();
        e.params.set(s, "size", [g.f(0.1, 0.2), g.f(0.1, 0.2), 0.0, 0.0], None).unwrap();
        e.params.set(s, "rotation", at(g.f(0.0, 40.0)), None).unwrap();
        e.params.set(s, "feather", at(g.f(1.0, 30.0)), None).unwrap();
        c.fx.push(e);
        for _ in 0..g.n(3) {
            c.fx.push(effect(p, g, false))
        }
    } else {
        for _ in 0..g.n(3) {
            let mut e = effect(p, g, !central);
            while central && !["corner_pin", "mosaic", "tilt_shift"].contains(&e.kind.as_str()) {
                e = effect(p, g, false)
            }
            // (its blur goes to the edges of the picture, which are no edges of the frame any more)
            if e.kind == "tilt_shift" {
                e.params.set(schemas::video_fx("tilt_shift").unwrap(), "radius", at(0.0), None).unwrap();
                e.params.set(schemas::video_fx("tilt_shift").unwrap(), "saturation", at(-100.0), None).unwrap()
            }
            c.fx.push(e)
        }
    }
    if g.one(2) {
        c.grade = Some(Arc::new(grade(p, g, w as u32)));
        let v = Arc::new(Grade { name: "B".into(), ..grade(p, g, w as u32) });
        c.versions.push(v)
    }
}
/// A timeline of any clips. `central`: pictures as they are fitted, with what belongs to them.
fn scene(p: &mut Project, g: &mut Rng, seq: Id, media: &[Id], central: bool, nested: &[Id]) {
    let size = p.seq(seq).map(|s| (s.width, s.height)).unwrap();
    let tracks = if central { 1 } else { 2 + g.n(3) };
    let mut made = vec![];
    for n in 0..tracks {
        let kind = if central || n == 0 { 0 } else { g.n(6) };
        let mut c = Clip { id: p.new_id(), start: Time::ZERO, dur: Time::from_secs(2.0), name: format!("c{n}"), ..Default::default() };
        match kind {
            1 => {
                (c.kind, c.generator) = (ClipKind::Generator, g.of(&["checkerboard", "gradient", "grid", "smpte_bars", "solid"]).into());
            }
            2 => {
                c.kind = ClipKind::Title;
                let s = schemas::title();
                c.gen_params.set_text("text", "Wide\nand far");
                c.gen_params.set(s, "size", at(g.f(40.0, 200.0)), None).unwrap();
                c.gen_params.set(s, "position", [g.f(0.2, 0.8), g.f(0.2, 0.8), 0.0, 0.0], None).unwrap();
                c.gen_params.set(s, "box", at(1.0), None).unwrap();
                c.gen_params.set(s, "shadow", at(1.0), None).unwrap();
            }
            3 => c.kind = ClipKind::Adjustment,
            4 if !nested.is_empty() => {
                (c.kind, c.sequence) = (ClipKind::Compound, g.of(nested));
            }
            _ => c.media = if central { media[0] } else { g.of(media) },
        }
        dress(p, g, &mut c, size, central);
        made.push(c);
    }
    let grade = g.one(3).then(|| Arc::new(grade(p, g, size.0)));
    let ids: Vec<Id> = made.iter().map(|_| p.new_id()).collect();
    let s = p.seq_mut(seq).unwrap();
    s.video = made.into_iter().zip(ids).map(|(c, id)| Arc::new(Track { id, kind: TrackKind::Video, clips: vec![Arc::new(c)], ..Default::default() })).collect();
    if !central {
        s.grade = grade
    }
}
const WIDE: [(u32, u32); 6] = [(3840, 2160), (1920, 1080), (1280, 720), (960, 540), (2560, 1440), (640, 360)];
/// The frame at the new size is the frame at the old size.
#[test]
fn random_timelines_look_the_same_at_another_size() {
    let mut bad = vec![];
    let n: u64 = std::env::var("PN_SIZE_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(40);
    for seed in 1..=n {
        let mut g = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let from = g.of(&WIDE);
        let r = Rig::new("random", from);
        let (seq, media) = (r.seq(), r.media.clone());
        r.edit(|p| {
            let inner = edit::new_sequence(p, "inner", FrameRate::new(25, 1), 1280, 720, 1, 0).unwrap();
            scene(p, &mut g, inner, &media, false, &[]);
            let odd = edit::new_sequence(p, "odd", FrameRate::new(25, 1), 1080, 1080, 1, 0).unwrap();
            scene(p, &mut g, odd, &media, false, &[]);
            scene(p, &mut g, seq, &media, false, &[inner, odd]);
            // (what is usual counts for the clips that do not say it)
            for q in [inner, odd, seq] {
                p.seq_mut(q).unwrap().scaling = if g.one(2) { g.n(4) as u8 } else { 0 }
            }
            p.active_sequence = seq
        });
        let times = [0.0, 0.5, 1.3];
        let was = r.app.project();
        let nested = was.seq(seq).unwrap().video.iter().any(|t| t.clips[0].is_nested());
        let shot = |t: f64| if nested { r.whole(seq, t) } else { r.shot(seq, t, 480, 270) };
        let before: Vec<Image> = times.iter().map(|t| shot(*t)).collect();
        let ids: Vec<Id> = was.seq(seq).unwrap().video.iter().map(|t| t.clips[0].id).collect();
        let alone: Vec<Image> = if std::env::var_os("PN_SIZE_ALONE").is_some() { ids.iter().map(|c| r.shot_of(seq, 0.0, 480, 270, Some(*c))).collect() } else { vec![] };
        let to = loop {
            let t = g.of(&WIDE);
            if t != from {
                break t;
            }
        };
        let o = r.resize(to.0, to.1);
        for (c, a) in ids.iter().zip(&alone) {
            let (m, far) = differ(a, &r.shot_of(seq, 0.0, 480, 270, Some(*c)));
            let x = was.seq(seq).unwrap().clip(*c).unwrap();
            eprintln!("seed {seed} {from:?} {to:?} clip {c} {:?} {} mean {:.2} far {:.2} %, {:?} {} grade {:?}", x.kind, x.generator, m * 255.0, far * 100.0, x.fx.iter().map(|f| (f.kind.clone(), f.params.to_view(schemas::video_fx(&f.kind).unwrap(), None).to_string())).collect::<Vec<_>>(), x.video.to_view(schemas::clip_video(), Some(Time::ZERO)), x.grade.as_ref().map(|g| (g.nodes[0].params.to_view(schemas::node(), None).to_string(), g.nodes[0].windows.iter().map(|w| w.kind).collect::<Vec<_>>())));
        }
        let left = o["followed"]["left"].as_array().map_or(0, Vec::len);
        let odd = |(m, far): (f64, f64)| if nested { m > 1.2 / 255.0 || far > 0.05 } else { m > 0.5 / 255.0 || far > 0.005 };
        // the radius that is meant when none is set is one pixel, and 0.2 is the least
        let fine = was.seq(seq).unwrap().video.iter().flat_map(|t| t.clips[0].grade.iter().chain(&t.clips[0].versions)).any(|g| g.nodes[0].params.is_default("sharpen_radius") || g.nodes[0].params.float(schemas::node(), "sharpen_radius", Time::ZERO) < 2.0);
        for (t, b) in times.iter().zip(&before) {
            let (m, far) = differ(b, &shot(*t));
            if odd((m, far)) {
                bad.push(format!("seed {seed} {from:?} to {to:?} at {t}: mean {:.2}, {:.2} % differ, {:?}", m * 255.0, far * 100.0, was.seq(seq).unwrap().video.iter().map(|t| (t.clips[0].kind, t.clips[0].fx.iter().map(|f| f.kind.clone()).collect::<Vec<_>>(), t.clips[0].video.to_view(schemas::clip_video(), None))).collect::<Vec<_>>()));
                break;
            }
        }
        if left > 0 && !(fine && to.0 * 5 <= from.0) {
            bad.push(format!("seed {seed}: {}", o["followed"]))
        }
        // there and back
        r.resize(from.0, from.1);
        for (t, b) in times.iter().zip(&before).take(1) {
            let (m, far) = differ(b, &shot(*t));
            if odd((m, far)) && !(fine && to.0 * 5 <= from.0) {
                bad.push(format!("seed {seed}: and back: mean {:.2}, {:.2} % differ", m * 255.0, far * 100.0))
            }
        }
        r.ok("history", json!({"op": "undo"}));
        r.ok("history", json!({"op": "undo"}));
        assert!(*r.app.project() == *was, "seed {seed}: undo");
    }
    assert!(bad.is_empty(), "{} of {n}: {:#?}", bad.len(), &bad[..bad.len().min(6)]);
}

// ------------------------------------------------------------------ another shape
/// Pictures that are fitted are in the middle, and what lies over them (windows, regions, masks, borders, shadows, bendings, crops) is as it was to them.
#[test]
fn in_another_shape_what_belongs_to_a_picture_stays_on_it() {
    // (old frame, new frame): the picture is a part of the new one, pixel for pixel
    let shapes = [((1280, 720), (640, 1360)), ((1280, 720), (1280, 1440)), ((1280, 720), (1920, 720)), ((2560, 1440), (640, 640)), ((640, 360), (1280, 1000))];
    let mut bad = vec![];
    let n: u64 = std::env::var("PN_SIZE_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(40);
    for seed in 1..=n {
        let mut g = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let (from, to) = g.of(&shapes);
        let r = Rig::new("shape", from);
        let (seq, media) = (r.seq(), r.media.clone());
        r.edit(|p| {
            scene(p, &mut g, seq, &media, true, &[]);
            // still blur and sharpening reach over the edge of the picture
            let s = p.seq_mut(seq).unwrap();
            let c = Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[0]);
            if let Some(g) = &mut c.grade {
                let n = &mut Arc::make_mut(g).nodes[0];
                n.params.reset("blur");
                n.params.reset("sharpen")
            }
        });
        let k = (to.0 as f64 / from.0 as f64).min(to.1 as f64 / from.1 as f64);
        let (w, h) = ((from.0 as f64 * k) as u32, (from.1 as f64 * k) as u32);
        // (an output of at most 640)
        let d = (w.max(h)).div_ceil(640).max(1);
        let d = if w % d == 0 && h % d == 0 && to.0 % d == 0 && to.1 % d == 0 && (to.0 - w) % (2 * d) == 0 && (to.1 - h) % (2 * d) == 0 { d } else { 1 };
        let was = r.app.project();
        for t in [0.0, 1.1] {
            let before = r.shot(seq, t, w / d, h / d);
            let o = r.resize(to.0, to.1);
            let after = r.shot(seq, t, to.0 / d, to.1 / d);
            let (x, y) = (((to.0 - w) / 2 / d) as usize, ((to.1 - h) / 2 / d) as usize);
            let px = (0..(h / d) as usize).flat_map(|j| after.px[(y + j) * after.w as usize + x..][..(w / d) as usize].to_vec()).collect();
            let part = Image { w: w / d, h: h / d, px, color_space: after.color_space.clone() };
            let (m, far) = differ(&before, &part);
            let c = &was.seq(seq).unwrap().video[0].clips[0];
            if m > 1.2 / 255.0 || far > 0.025 {
                bad.push(format!("seed {seed} {from:?} to {to:?} at {t}: mean {:.2}, {:.2} % differ, {:?} {} {:?} {o}", m * 255.0, far * 100.0, c.fx.iter().map(|f| (f.kind.clone(), f.params.to_view(schemas::video_fx(&f.kind).unwrap(), None).to_string())).collect::<Vec<_>>(), c.video.to_view(schemas::clip_video(), None), c.grade.as_ref().map(|g| g.nodes[0].windows.iter().map(|w| w.kind).collect::<Vec<_>>())));
                break;
            }
            r.ok("history", json!({"op": "undo"}));
            assert!(*r.app.project() == *was);
        }
    }
    assert!(bad.is_empty(), "{} of {n}: {:#?}", bad.len(), &bad[..bad.len().min(6)]);
}
/// Corners, middles, and everything in between: the middle of a picture is at the same share of the frame, it has the factor of its fit, and what was
/// in the frame is in the frame.
#[test]
fn in_another_shape_pictures_keep_their_share_of_the_frame() {
    let sizes = [(1920, 1080), (1080, 1920), (3840, 2160), (1080, 1080), (2048, 858), (1440, 1080), (720, 1280)];
    let mut said = 0;
    let r = Rig::new("share", (1920, 1080));
    let (seq, media) = (r.seq(), r.media.clone());
    for seed in 1..=400u64 {
        let mut g = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let (from, to) = (g.of(&sizes), g.of(&sizes));
        if from == to {
            continue;
        }
        r.resize(from.0, from.1);
        r.edit(|p| {
            scene(p, &mut g, seq, &media, false, &[]);
            let s = p.seq_mut(seq).unwrap();
            for t in &mut s.video {
                let c = Arc::make_mut(&mut Arc::make_mut(t).clips[0]);
                for i in ["pitch", "yaw"] {
                    c.video.reset(i)
                }
                // (off it stays off: there is nothing that could be moved)
                c.video.set_off(schemas::clip_video(), "position", false).unwrap();
                // what turns and grows about an anchor of its own keeps its way about it, not its share
                if c.video.animated("anchor") || c.video.animated("zoom") {
                    c.video.reset("anchor")
                }
            }
        });
        let was = r.app.project();
        let (a, _) = (was.seq(seq).unwrap().clone(), ());
        let o = r.resize(to.0, to.1);
        let b = r.app.project().seq(seq).unwrap().clone();
        for (x, y) in a.video.iter().zip(&b.video) {
            let (c, d) = (&x.clips[0], &y.clips[0]);
            let info = was.media.get(&c.media).filter(|_| c.kind == ClipKind::Media).map(|m| (m.info.video[0].width as f64, m.info.video[0].height as f64));
            let (src0, src1) = (info.unwrap_or((from.0 as f64, from.1 as f64)), info.unwrap_or((to.0 as f64, to.1 as f64)));
            let fit = c.video.value(schemas::clip_video(), "fit", Time::ZERO)[0] as i32;
            for (n, t) in [0.0, 0.3, 0.7, 1.2, 1.9].map(Time::from_secs).into_iter().enumerate() {
                let (p, q) = (pn_render::geometry(c, t, src0.0, src0.1, &a, from.0, from.1), pn_render::geometry(d, t, src1.0, src1.1, &b, to.0, to.1));
                let mid = |g: &pn_render::Geometry, s: (u32, u32)| [(g.bounds[0] + g.bounds[2]) / 2.0 / s.0 as f64, (g.bounds[1] + g.bounds[3]) / 2.0 / s.1 as f64];
                let (u, v) = (mid(&p, from), mid(&q, to));
                assert!((u[0] - v[0]).abs() < 2e-3 && (u[1] - v[1]).abs() < 2e-3, "seed {seed} {from:?} {to:?} {:?} at {t:?}: {u:?} {v:?} {} {}", c.kind, c.video.to_view(schemas::clip_video(), Some(t)), d.video.to_view(schemas::clip_video(), Some(t)));
                // its size is as it is fitted; one that is shown pixel by pixel as if it were
                let k = |s: (f64, f64), f: (u32, u32)| {
                    let k = (f.0 as f64 / s.0, f.1 as f64 / s.1);
                    match fit { 1 => (k.0.max(k.1), k.0.max(k.1)), 2 => k, 3 => (1.0, 1.0), _ => (k.0.min(k.1), k.0.min(k.1)) }
                };
                let (k0, k1) = (k(src0, from), k(src1, to));
                let want = (k1.0 * src1.0 / (k0.0 * src0.0), k1.1 * src1.1 / (k0.1 * src0.1));
                let fitted = |s: (f64, f64), f: (u32, u32)| (f.0 as f64 / s.0).min(f.1 as f64 / s.1);
                let want = if fit == 3 && info.is_some() { (fitted(src1, to) / fitted(src0, from), fitted(src1, to) / fitted(src0, from)) } else { want };
                let got = (q.size.0 / p.size.0, q.size.1 / p.size.1);
                assert!((got.0 / want.0 - 1.0).abs() < 0.012 && (got.1 / want.1 - 1.0).abs() < 0.012, "seed {seed} {from:?} {to:?} fit {fit}: {got:?} {want:?}");
                // how much of its box is in the frame
                let inside = |g: &pn_render::Geometry, s: (u32, u32)| {
                    let on = |a: f64, b: f64, n: u32| (b.min(n as f64) - a.max(0.0)).max(0.0) / (b - a).max(1e-9);
                    on(g.bounds[0], g.bounds[2], s.0) * on(g.bounds[1], g.bounds[3], s.1)
                };
                // (at its ends and its keys; what is cropped away was not seen)
                if [0, 2].contains(&n) && c.video.is_default("crop") && inside(&p, from) > 0.999 && info.is_some() && inside(&q, to) < 0.9 {
                    let l = o["followed"]["left"].to_string();
                    assert!(l.contains(&format!("\"clip:{}\"", c.id)) && l.contains("out_of_frame"), "seed {seed} {from:?} {to:?} fit {fit}: not said: {o}");
                    said += 1
                }
            }
        }
    }
    assert!(said > 0);
}
fn near(what: &str, a: [f32; 4], b: [f32; 4]) {
    assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-2 * b.abs().max(0.02)), "{what}: {a:?}, should be {b:?}")
}
/// Number by number, from 1920 x 1080 to 720 x 1280: a fitted picture has the factor 0.375, lengths of 1080 lines (which have 1.185) 0.3164.
#[test]
fn in_another_shape_in_numbers() {
    let r = Rig::new("numbers", (1920, 1080));
    let seq = r.seq();
    let fx = |p: &mut Project, kind: &str, v: &[(&str, [f32; 4])]| {
        let s = schemas::video_fx(kind).unwrap();
        let mut e = Effect::new(p.new_id(), kind);
        v.iter().for_each(|(k, v)| e.params.set(s, k, *v, None).unwrap());
        e
    };
    let two = |a: f32, b: f32| [a, b, 0.0, 0.0];
    // stretched: each axis has its own factor
    let stretched = r.place(0, "V1", &[("fit", at(2.0)), ("crop", [100.0, 200.0, 50.0, 80.0]), ("anchor", two(40.0, 40.0)), ("crop_soft", at(10.0))]);
    let own = r.place(0, "V2", &[("position", two(600.0, -300.0)), ("zoom", two(0.3, 0.3))]);
    let (mut adjust, mut title, mut solid) = (0, 0, 0);
    r.edit(|p| {
        let mut made = vec![];
        for kind in [ClipKind::Adjustment, ClipKind::Title, ClipKind::Generator] {
            let mut c = Clip { id: p.new_id(), kind, dur: Time::from_secs(2.0), ..Default::default() };
            c.fx = vec![fx(p, "mosaic", &[("center", two(0.7, 0.3)), ("region_size", two(0.1, 0.1)), ("size", at(40.0))]), fx(p, "gaussian_blur", &[("radius", at(20.0))])];
            match kind {
                ClipKind::Title => c.gen_params.set_text("text", "A"),
                ClipKind::Generator => {
                    c.generator = "grid".into();
                    c.gen_params.set(schemas::generator("grid").unwrap(), "spacing", at(120.0), None).unwrap()
                }
                _ => {}
            }
            made.push(c)
        }
        (adjust, title, solid) = (made[0].id, made[1].id, made[2].id);
        let ids: Vec<Id> = made.iter().map(|_| p.new_id()).collect();
        // an effect as a node, a round window and a frame of one, an untouched vignette, a wipe
        let mut n = Node { id: p.new_id(), kind: NodeType::Fx, fx: "gaussian_blur".into(), ..Default::default() };
        n.params.set(schemas::video_fx("gaussian_blur").unwrap(), "radius", at(30.0), None).unwrap();
        let mut w = Window { id: p.new_id(), kind: WindowType::Circle, ..Default::default() };
        w.params.set(schemas::window(), "softness", [0.2; 4], None).unwrap();
        let mut q = Window { id: p.new_id(), kind: WindowType::Gradient, ..Default::default() };
        q.params.set(schemas::window(), "softness", [0.2; 4], None).unwrap();
        let c = Node { id: p.new_id(), windows: vec![w, q], inputs: vec![n.id], ..Default::default() };
        let (v, m) = (fx(p, "vignette", &[]), fx(p, "vignette", &[("center", two(0.6, 0.5))]));
        let x = p.clip_mut(seq, own).unwrap();
        x.fx = vec![v, m];
        x.grade = Some(Arc::new(Grade { output: c.id, nodes: vec![n, c], ..Default::default() }));
        let mut t = Transition { kind: "wipe".into(), dur: Time::from_secs(0.4), ..Default::default() };
        t.params.set(schemas::transition("wipe").unwrap(), "border", at(40.0), None).unwrap();
        x.head = Some(t);
        let s = p.seq_mut(seq).unwrap();
        s.video.extend(made.into_iter().zip(ids).map(|(c, id)| Arc::new(Track { id, kind: TrackKind::Video, clips: vec![Arc::new(c)], ..Default::default() })))
    });
    let o = r.resize(720, 1280);
    assert_eq!(o["followed"]["size"], "1920x1080→720x1280");
    let (k, lines) = (0.375f32, 0.375 / (1280.0 / 1080.0));
    near("crop", r.v(stretched, "crop"), [37.5, 75.0, 59.259, 94.815]);
    near("anchor", r.v(stretched, "anchor"), two(15.0, 47.407));
    near("softness of a crop", r.v(stretched, "crop_soft"), at(10.0 * (0.375f32 * 1280.0 / 1080.0).sqrt()));
    near("position", r.v(own, "position"), two(225.0, -355.556));
    let f = |c: Id, n: usize, id: &str| {
        let e = r.clip(c).fx[n].clone();
        e.params.value(schemas::video_fx(&e.kind).unwrap(), id, Time::ZERO)
    };
    // an adjustment lies over the picture that fills the frame; a title and a generator have a place of their own
    near("adjustment", f(adjust, 0, "center"), two(0.7, 0.5 - 0.2 * lines));
    near("adjustment", f(adjust, 0, "region_size"), two(0.1, 0.1 * lines));
    near("adjustment", f(adjust, 1, "radius"), at(20.0 * lines));
    near("title", f(title, 0, "center"), two(0.7, 0.3));
    let side = 720.0 / 1080.0;
    near("title", f(title, 1, "radius"), at(20.0 * side / (1280.0 / 1080.0)));
    near("title", f(title, 0, "region_size"), two(0.1 * side / k, 0.1 * side / (1280.0 / 1080.0)));
    near("generator", f(solid, 0, "center"), two(0.7, 0.3));
    near("generator", f(solid, 1, "radius"), at(20.0 * lines));
    let g = r.clip(solid).gen_params.value(schemas::generator("grid").unwrap(), "spacing", Time::ZERO);
    near("grid", g, at(120.0 * lines));
    assert_eq!(f(own, 0, "center"), two(0.5, 0.5), "a vignette that nobody moved");
    assert!(r.clip(own).fx[0].params.is_default("center"));
    // 0.6 of the frame is 192 to the right of its middle, 408 to the left of the picture's
    near("vignette", f(own, 1, "center"), two(0.5 + (225.0 + 0.375 * (192.0 - 600.0)) / 720.0, 0.5 + (-355.556 + 0.375 * 300.0) / 1280.0));
    let g = r.clip(own).grade.clone().unwrap();
    near("node", g.nodes[0].params.value(schemas::video_fx("gaussian_blur").unwrap(), "radius", Time::ZERO), at(30.0 * lines));
    let soft = |n: usize| g.nodes[1].windows[n].params.value(schemas::window(), "softness", Time::ZERO);
    assert_eq!(soft(0), [0.2; 4], "a round window is soft by its own size");
    near("gradient", soft(1), [0.2 * lines; 4]);
    near("wipe", r.clip(own).head.clone().unwrap().params.value(schemas::transition("wipe").unwrap(), "border", Time::ZERO), at(40.0 * lines));
    // nothing but titles and generators: the shorter side says how large
    let r = Rig::new("numbers-titles", (1920, 1080));
    let seq = r.seq();
    r.edit(|p| {
        let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "grid".into(), dur: Time::from_secs(2.0), ..Default::default() };
        c.gen_params.set(schemas::generator("grid").unwrap(), "spacing", at(120.0), None).unwrap();
        Arc::make_mut(&mut p.seq_mut(seq).unwrap().video[0]).clips = vec![Arc::new(c)]
    });
    r.resize(720, 1280);
    let c = r.app.project().seq(seq).unwrap().video[0].clips[0].clone();
    near("grid alone", c.gen_params.value(schemas::generator("grid").unwrap(), "spacing", Time::ZERO), at(120.0 * side / (1280.0 / 1080.0)));
}
/// What a timeline's scaling makes of a clip is what the clip's own would make of it.
#[test]
fn the_usual_scaling_counts_as_the_own_one() {
    for (fit, name) in [(1u8, "fill"), (2, "stretch"), (3, "pixels")] {
        for to in [(1080, 1920), (960, 540), (1080, 1080)] {
            let r = Rig::new(&format!("usual-{name}"), (1920, 1080));
            let mut all = vec![];
            for own in [true, false] {
                if !own {
                    r.ok("timeline", json!({"op": "create", "name": "usual", "rate": "25", "size": [1920, 1080]}));
                }
                let c = r.place(1, "V1", &[("position", [120.0, -60.0, 0.0, 0.0]), ("anchor", [50.0, 10.0, 0.0, 0.0]), ("crop", [40.0, 0.0, 20.0, 10.0])]);
                let seq = r.seq();
                r.edit(|p| {
                    let mut n = Node { id: p.new_id(), ..Default::default() };
                    n.windows.push(Window { id: p.new_id(), kind: WindowType::Circle, ..Default::default() });
                    let c = p.clip_mut(seq, c).unwrap();
                    c.grade = Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }));
                    if own { c.video.set(schemas::clip_video(), "fit", at(fit as f32), None).unwrap() } else { p.seq_mut(seq).unwrap().scaling = fit }
                });
                let o = r.resize(to.0, to.1);
                let x = r.clip(c);
                let s = schemas::clip_video();
                let v: Vec<[f32; 4]> = ["position", "anchor", "crop", "zoom"].iter().map(|k| x.video.value(s, k, Time::ZERO)).collect();
                let w = &x.grade.as_ref().unwrap().nodes[0].windows[0].params;
                let w: Vec<[f32; 4]> = ["center", "size"].iter().map(|k| w.value(schemas::window(), k, Time::ZERO)).collect();
                all.push((v, w, o["followed"]["left"].as_array().map_or(0, Vec::len)));
            }
            assert_eq!(all[0], all[1], "{name} to {to:?}");
        }
    }
}
/// What is left is left of the right clips, for the right reason.
#[test]
fn what_could_not_follow_is_named() {
    let r = Rig::new("named", (1920, 1080));
    let seq = r.seq();
    // it fills the frame, and what would leave it is cropped away
    let cropped = r.place(0, "V1", &[("fit", at(1.0)), ("crop", [700.0, 700.0, 0.0, 0.0])]);
    let o = r.resize(1080, 1920);
    assert_eq!(o["followed"]["left"], json!([]), "{o}");
    assert!(r.app.engine.doc.undo());
    // bent until its horizon is in the frame
    r.edit(|p| {
        let s = schemas::video_fx("corner_pin").unwrap();
        let mut e = Effect::new(p.new_id(), "corner_pin");
        for (id, v) in [("top_left", [0.45, 0.4]), ("top_right", [0.55, 0.4]), ("bottom_left", [0.0, 1.0]), ("bottom_right", [1.0, 1.0])] {
            e.params.set(s, id, [v[0], v[1], 0.0, 0.0], None).unwrap()
        }
        let c = p.clip_mut(seq, cropped).unwrap();
        (c.video, c.fx) = (Default::default(), vec![e])
    });
    let o = r.resize(1080, 1920);
    assert_eq!(o["followed"]["left"], json!([{"clip": format!("clip:{cropped}"), "why": ["pin"]}]), "{o}");
    assert!(o["warnings"].to_string().contains("corner pin"), "{o}");
    assert!(r.app.engine.doc.undo());
    // pasted: the new clip is named, with its group
    let blur = |p: &mut Project| {
        let mut n = Node { id: p.new_id(), ..Default::default() };
        n.params.set(schemas::node(), "blur", at(40.0), None).unwrap();
        Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }))
    };
    r.edit(|p| {
        let id = p.new_id();
        let g = GradeGroup { id, name: "g".into(), post: blur(p), ..Default::default() };
        p.groups.push(g);
        let c = p.clip_mut(seq, cropped).unwrap();
        (c.fx, c.group) = (vec![], id);
        c.video.set(schemas::clip_video(), "position", [20000.0, 10.0, 0.0, 0.0], None).unwrap()
    });
    r.ok("edit", json!({"op": "copy", "clips": [format!("clip:{cropped}")]}));
    r.ok("timeline", json!({"op": "create", "name": "large", "rate": "25", "size": [3840, 2160]}));
    let o = r.ok("edit", json!({"op": "paste", "at": "0s"}));
    let new = r.app.project().seq(r.seq()).unwrap().video[0].clips[0].id;
    assert_ne!(new, cropped);
    assert_eq!((&o["followed"]["clips"], &o["followed"]["size"]), (&json!(1), &json!("1920x1080→3840x2160")), "{o}");
    assert_eq!(o["followed"]["left"], json!([{"clip": format!("clip:{new}"), "why": ["limit", "group"]}]), "{o}");
    // attributes: those that they were put on
    let to = r.place(0, "V2", &[]);
    let o = r.ok("edit", json!({"op": "paste_attributes", "clips": [format!("clip:{to}")], "what": ["transform"]}));
    assert_eq!((&o["followed"]["clips"], &o["followed"]["left"]), (&json!(1), &json!([{"clip": format!("clip:{to}"), "why": ["limit"]}])), "{o}");
    near("pasted", r.v(to, "position"), [32768.0, 20.0, 0.0, 0.0]);
}
/// What a composition draws is drawn for a frame: of another shape it is named, of the same shape it looks the same.
#[test]
fn compositions_are_named() {
    let r = Rig::new("compositions", (1920, 1080));
    let seq = r.seq();
    let c = r.place(0, "V1", &[]);
    let o = r.ok("comp", json!({"op": "create", "clips": [format!("clip:{c}")], "name": "c"}));
    let id = r.app.project().seq(seq).unwrap().video.iter().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Comp).unwrap_or_else(|| panic!("{o}")).id;
    let o = r.resize(1280, 720);
    assert!(o["followed"].is_null(), "{o}");
    let o = r.resize(1080, 1920);
    assert_eq!(o["followed"]["left"], json!([{"clip": format!("clip:{id}"), "why": ["composition"]}]), "{o}");
    assert!(o["warnings"].to_string().contains("composition"), "{o}");
}
/// A version of a timeline in another size: of the same shape it looks the same.
#[test]
fn a_variant_of_the_same_shape_looks_the_same() {
    let r = Rig::new("variant", (1920, 1080));
    let seq = r.seq();
    let c = r.place(1, "V1", &[("position", [200.0, -100.0, 0.0, 0.0]), ("zoom", [0.5, 0.5, 0.0, 0.0]), ("crop", [100.0, 0.0, 50.0, 0.0])]);
    r.edit(|p| {
        let mut n = Node { id: p.new_id(), ..Default::default() };
        n.params.set(schemas::node(), "blur", at(30.0), None).unwrap();
        p.clip_mut(seq, c).unwrap().grade = Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }))
    });
    let o = r.ok("variant", json!({"op": "create", "size": [960, 540], "reframe": false}));
    let v: Id = o["timeline"].as_str().unwrap().trim_start_matches("timeline:").parse().unwrap();
    alike("the variant", &r.shot(seq, 0.5, 480, 270), &r.shot(v, 0.5, 480, 270));
    // nothing changed: it is not behind its master
    assert_eq!(r.ok("variant", json!({"op": "list"}))["behind"], 0);
}
/// A picture that fills the frame is cut by another shape: that is said, with the clip; what is fitted is not.
#[test]
fn what_leaves_the_frame_is_said() {
    let r = Rig::new("leaves", (1920, 1080));
    let fill = r.place(0, "V1", &[("fit", at(1.0))]);
    let pip = r.place(0, "V2", &[("zoom", [0.3, 0.3, 0.0, 0.0]), ("position", [600.0, -300.0, 0.0, 0.0])]);
    let o = r.resize(1080, 1920);
    let left = &o["followed"]["left"];
    assert_eq!(*left, json!([{"clip": format!("clip:{fill}"), "why": ["out_of_frame"]}]), "{o}");
    assert!(o["warnings"].to_string().contains(&format!("clip:{fill}")) && o["warnings"].to_string().contains("out of the frame"), "{o}");
    // in its corner: the same share, inside
    assert_eq!(r.v(pip, "position"), [337.5, -533.3333, 0.0, 0.0]);
    let s = r.app.project().seq(r.seq()).unwrap().clone();
    let b = pn_render::geometry(&r.clip(pip), Time::ZERO, 800.0, 450.0, &s, 1080, 1920).bounds;
    assert!(b[0] > 540.0 && b[2] < 1080.0 && b[1] > 0.0 && b[3] < 960.0, "{b:?}");
    // turned in space, and moving below a window
    r.ok("history", json!({"op": "undo"}));
    r.edit(|p| {
        let s = p.active_sequence;
        p.clip_mut(s, pip).unwrap().video.set(schemas::clip_video(), "yaw", at(30.0), None).unwrap();
        let mut g = Rng(7);
        let w = window(p, &mut g);
        let n = Node { id: p.new_id(), windows: vec![w], ..Default::default() };
        let c = p.clip_mut(s, fill).unwrap();
        c.grade = Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }));
        for (t, x) in [(0.0, 0.0), (1.0, 300.0)] {
            c.video.add_key(schemas::clip_video(), "position", Keyframe::vec(Time::from_secs(t), [x, 0.0, 0.0, 0.0])).unwrap()
        }
    });
    let o = r.resize(1080, 1920);
    let l = o["followed"]["left"].as_array().unwrap();
    let why = |c: Id| l.iter().find(|x| x["clip"] == format!("clip:{c}")).map_or(String::new(), |x| x["why"].to_string());
    assert!(why(pip).contains("perspective") && why(fill).contains("moving"), "{o}");
    // a value that is at its limit
    r.ok("history", json!({"op": "undo"}));
    r.edit(|p| {
        let s = p.active_sequence;
        p.clip_mut(s, pip).unwrap().video.set(schemas::clip_video(), "position", [30000.0, 0.0, 0.0, 0.0], None).unwrap()
    });
    let o = r.resize(3840, 2160);
    assert!(o["followed"]["left"].to_string().contains("limit"), "{o}");
}

/// The width is typed, then the height: the same as both at once.
#[test]
fn in_two_steps_as_in_one() {
    let mut bad = vec![];
    for seed in 1..=40u64 {
        let mut g = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let (from, to) = (g.of(&WIDE), g.of(&[(1920, 1080), (1280, 720), (1080, 1920), (3840, 2160), (1080, 1080)]));
        let r = Rig::new("steps", from);
        let (seq, media) = (r.seq(), r.media.clone());
        r.edit(|p| scene(p, &mut g, seq, &media, false, &[]));
        // (a value that does not fit in between stays at its limit)
        let o = r.resize(to.0, to.1);
        let once = r.shot(seq, 0.6, to.0 / 5, to.1 / 5);
        if o["diff"].as_object().is_none_or(|d| d.is_empty()) {
            continue;
        }
        assert!(r.app.engine.doc.undo());
        let a = r.resize(to.0, from.1);
        let b = r.resize(to.0, to.1);
        let d = differ(&once, &r.shot(seq, 0.6, to.0 / 5, to.1 / 5));
        if (d.0 > 0.5 / 255.0 || d.1 > 0.005) && ![&o, &a, &b].iter().any(|o| o["followed"].to_string().contains("limit")) {
            let two = r.app.project();
            r.app.engine.doc.undo();
            r.app.engine.doc.undo();
            r.resize(to.0, to.1);
            let one = r.app.project();
            let mut far = vec![];
            for (x, y) in one.seq(seq).unwrap().video.iter().zip(&two.seq(seq).unwrap().video) {
                let (c, d) = (&x.clips[0], &y.clips[0]);
                let mut look = |what: &str, s: &ParamSchema, a: &params::ParamSet, b: &params::ParamSet| {
                    for p in s.defs {
                        for t in [0.0, 0.6].map(Time::from_secs) {
                            let (u, v) = (a.value(s, p.id, t), b.value(s, p.id, t));
                            if u.iter().zip(&v).any(|(u, v)| (u - v).abs() > 0.01 * u.abs().max(0.2)) {
                                far.push(format!("{:?} fit {} {what}.{} at {t:?}: {u:?} {v:?}", c.kind, c.video.value(schemas::clip_video(), "fit", t)[0], p.id))
                            }
                        }
                    }
                };
                look("video", schemas::clip_video(), &c.video, &d.video);
                c.fx.iter().zip(&d.fx).for_each(|(a, b)| look(&a.kind, schemas::video_fx(&a.kind).unwrap(), &a.params, &b.params));
                for (g, h) in c.grade.iter().zip(&d.grade) {
                    look("node", schemas::node(), &g.nodes[0].params, &h.nodes[0].params);
                    g.nodes[0].windows.iter().zip(&h.nodes[0].windows).for_each(|(a, b)| look("window", schemas::window(), &a.params, &b.params))
                }
            }
            bad.push(format!("seed {seed} {from:?} {to:?}: {d:?} {far:#?}"))
        }
    }
    assert!(bad.is_empty(), "{} {:#?}", bad.len(), &bad[..bad.len().min(6)]);
}

// ------------------------------------------------------------------ between timelines
/// All of a timeline is copied into another of another size.
#[test]
fn what_is_pasted_looks_the_same() {
    let mut bad = vec![];
    for seed in 1..=25u64 {
        let mut g = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let (from, to) = (g.of(&WIDE), g.of(&WIDE));
        let r = Rig::new("paste", from);
        let (seq, media) = (r.seq(), r.media.clone());
        r.edit(|p| {
            scene(p, &mut g, seq, &media, false, &[]);
            p.seq_mut(seq).unwrap().grade = None
        });
        let ids: Vec<String> = r.app.project().seq(seq).unwrap().video.iter().map(|t| format!("clip:{}", t.clips[0].id)).collect();
        r.ok("edit", json!({"op": "copy", "clips": ids}));
        r.ok("timeline", json!({"op": "create", "name": "other", "rate": "25", "size": [to.0, to.1]}));
        let other = r.seq();
        assert_ne!(other, seq);
        let was = r.app.project();
        let o = r.ok("edit", json!({"op": "paste", "at": "0s"}));
        for t in [0.0, 1.0] {
            let d = differ(&r.shot(seq, t, 480, 270), &r.shot(other, t, 480, 270));
            if d.0 > 0.5 / 255.0 || d.1 > 0.005 {
                bad.push(format!("seed {seed} {from:?} {to:?}: {d:?}"))
            }
        }
        let n = r.app.project().seq(other).unwrap().video.iter().flat_map(|t| &t.clips).count();
        assert_eq!(n, ids.len());
        if from == to {
            assert!(o["followed"].is_null(), "{o}")
        } else {
            // the new clips are named, and no other
            let said = o["followed"]["clips"].as_u64().unwrap_or(0) as usize;
            assert!(said <= n, "{o}");
        }
        r.ok("history", json!({"op": "undo"}));
        assert!(*r.app.project() == *was, "seed {seed}: undo");
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn attributes_stills_nodes_and_versions_follow() {
    let r = Rig::new("attributes", (3840, 2160));
    let seq = r.seq();
    let a = r.place(0, "V1", &[("position", [1200.0, -600.0, 0.0, 0.0]), ("crop", [400.0, 200.0, 100.0, 60.0]), ("zoom", [0.5, 0.5, 0.0, 0.0])]);
    let node = |p: &mut Project| {
        let mut n = Node { id: p.new_id(), ..Default::default() };
        n.params.set(schemas::node(), "blur", at(40.0), None).unwrap();
        n.params.set(schemas::node(), "key_blur", at(20.0), None).unwrap();
        n.params.set(schemas::node(), "sharpen", at(100.0), None).unwrap();
        n.params.set(schemas::node(), "qual_clean", [0.1, 0.0, 1.0, 30.0], None).unwrap();
        Grade { output: n.id, nodes: vec![n], ..Default::default() }
    };
    r.edit(|p| {
        let (g, v) = (node(p), node(p));
        let s = p.active_sequence;
        let c = p.clip_mut(s, a).unwrap();
        (c.grade, c.versions) = (Some(Arc::new(g)), vec![Arc::new(Grade { name: "B".into(), ..v })])
    });
    let n = |g: &Grade| ["blur", "key_blur", "sharpen_radius"].map(|i| g.nodes[0].params.float(schemas::node(), i, Time::ZERO));
    let clean = |g: &Grade| g.nodes[0].params.value(schemas::node(), "qual_clean", Time::ZERO);
    let still = r.ok("still", json!({"op": "grab", "clip": format!("clip:{a}"), "at": "0.5s"}))["id"].clone();
    r.ok("edit", json!({"op": "copy", "clips": [format!("clip:{a}")]}));
    r.ok("timeline", json!({"op": "create", "name": "other", "rate": "25", "size": [1920, 1080]}));
    let b = r.place(0, "V1", &[]);
    let o = r.ok("edit", json!({"op": "paste_attributes", "clips": [format!("clip:{b}")], "what": ["video", "grade"]}));
    assert_eq!((r.v(b, "position"), r.v(b, "crop"), r.v(b, "zoom")), ([600.0, -300.0, 0.0, 0.0], [200.0, 100.0, 50.0, 30.0], [0.5, 0.5, 0.0, 0.0]));
    assert_eq!((n(r.clip(b).grade.as_ref().unwrap()), clean(r.clip(b).grade.as_ref().unwrap())), ([20.0, 10.0, 0.5], [0.1, 0.0, 1.0, 15.0]));
    assert_eq!(o["followed"]["clips"], 1, "{o}");
    let c = r.place(0, "V2", &[]);
    r.ok("still", json!({"op": "apply", "id": still, "clips": [format!("clip:{c}")]}));
    assert_eq!(n(r.clip(c).grade.as_ref().unwrap()), [20.0, 10.0, 0.5], "still");
    // nodes by the clipboard, from the one timeline into the other
    let first = r.clip(a).grade.as_ref().unwrap().nodes[0].id;
    r.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{seq}")}));
    r.ok("grade_node", json!({"op": "copy", "clip": format!("clip:{a}"), "node": first}));
    let other = r.app.project().sequences.keys().copied().find(|s| *s != seq).unwrap();
    r.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{other}")}));
    r.ok("track", json!({"op": "add", "kind": "video"}));
    let d = r.place(0, "V3", &[]);
    r.ok("grade_node", json!({"op": "paste", "clip": format!("clip:{d}")}));
    let g = r.clip(d).grade.clone().unwrap();
    let x = g.nodes.iter().find(|n| n.params.float(schemas::node(), "blur", Time::ZERO) > 0.0).unwrap();
    assert_eq!(x.params.float(schemas::node(), "blur", Time::ZERO), 20.0, "nodes");
    // the size of their own timeline: the grade in use, and the versions
    r.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{seq}")}));
    r.resize(1920, 1080);
    let c = r.clip(a);
    assert_eq!((n(c.grade.as_ref().unwrap()), n(&c.versions[0])), ([20.0, 10.0, 0.5], [20.0, 10.0, 0.5]));
    // the still says which frame it is from
    assert_eq!(r.app.project().stills[0].frame, (3840, 2160));
    let e = r.place(0, "V2", &[]);
    r.ok("still", json!({"op": "apply", "id": still, "clips": [format!("clip:{e}")]}));
    assert_eq!(n(r.clip(e).grade.as_ref().unwrap()), [20.0, 10.0, 0.5], "still, after the size of its timeline has changed");
}
fn size_of(r: &Rig, seq: Id) -> (u32, u32) {
    r.app.project().seq(seq).map(|s| (s.width, s.height)).unwrap()
}
/// Timelines inside of timelines, whichever of them changes; compound clips that are taken apart.
#[test]
fn nested_timelines_follow() {
    let mut bad = vec![];
    for seed in 1..=20u64 {
        let mut g = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let r = Rig::new("nested", (1920, 1080));
        let (seq, media) = (r.seq(), r.media.clone());
        let (size, to) = (g.of(&WIDE), g.of(&WIDE));
        let mut inner = 0;
        let mut outer = 0;
        r.edit(|p| {
            inner = edit::new_sequence(p, "inner", FrameRate::new(25, 1), size.0, size.1, 1, 0).unwrap();
            scene(p, &mut g, inner, &media, false, &[]);
            p.seq_mut(inner).unwrap().grade = None;
            outer = p.new_id();
            let mut c = Clip { id: outer, kind: ClipKind::Compound, sequence: inner, dur: Time::from_secs(2.0), name: "in".into(), ..Default::default() };
            dress(p, &mut g, &mut c, (1920, 1080), false);
            c.fx.clear();
            let s = p.seq_mut(seq).unwrap();
            Arc::make_mut(&mut s.video[0]).clips = vec![Arc::new(c)];
            p.active_sequence = seq
        });
        let before = r.whole(seq, 0.4);
        let o = r.ok("param_set", json!({"target": format!("timeline:{inner}"), "values": {"size": [to.0, to.1]}}));
        let d = differ(&before, &r.whole(seq, 0.4));
        if d.0 > 1.5 / 255.0 || d.1 > 0.02 {
            bad.push(format!("seed {seed}: the inner one {size:?} {to:?}: {d:?} {o}"))
        }
        // plain, and taken apart in a frame of another size
        r.edit(|p| {
            let c = p.clip_mut(seq, outer).unwrap();
            (c.video, c.grade, c.versions) = (Default::default(), None, vec![])
        });
        let before = r.whole(seq, 0.4);
        // the same as when the inner one is made as large first, and that is taken apart
        let was = size_of(&r, inner);
        r.ok("param_set", json!({"target": format!("timeline:{inner}"), "values": {"size": [1920, 1080]}}));
        r.ok("compound", json!({"op": "decompose", "clip": format!("clip:{outer}")}));
        let same = r.whole(seq, 0.4);
        for _ in 0..1 + (was != (1920, 1080)) as usize {
            assert!(r.app.engine.doc.undo())
        }
        assert!(size_of(&r, inner) == was && r.app.project().seq(seq).unwrap().clip(outer).is_some());
        let o = r.ok("compound", json!({"op": "decompose", "clip": format!("clip:{outer}")}));
        let d = differ(&same, &r.whole(seq, 0.4));
        if d.0 > 0.5 / 255.0 || d.1 > 0.005 {
            bad.push(format!("seed {seed}: taken apart {to:?}: {d:?} {o}"))
        }
        assert_eq!(o["followed"].is_null(), was == (1920, 1080) || o["followed"]["clips"] == 0, "{o}");
        drop(before);
    }
    assert!(bad.is_empty(), "{bad:#?}");
    // of another shape it is not the same film
    let r = Rig::new("nested-shape", (1920, 1080));
    let seq = r.seq();
    let c = {
        let mut c = 0;
        r.edit(|p| {
            let i = edit::new_sequence(p, "inner", FrameRate::new(25, 1), 1080, 1080, 1, 0).unwrap();
            let x = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: Time::from_secs(2.0), ..Default::default() };
            Arc::make_mut(&mut p.seq_mut(i).unwrap().video[0]).clips = vec![Arc::new(x)];
            c = p.new_id();
            let x = Clip { id: c, kind: ClipKind::Compound, sequence: i, dur: Time::from_secs(2.0), ..Default::default() };
            Arc::make_mut(&mut p.seq_mut(seq).unwrap().video[0]).clips = vec![Arc::new(x)];
            p.active_sequence = seq
        });
        c
    };
    let e = format!("{:#}", call(&r.app, "compound", json!({"op": "decompose", "clip": format!("clip:{c}")})).unwrap_err());
    assert!(e.contains("another shape"), "{e}");
}
/// The grade of a group follows when nobody else uses it; else it stays, and that is said.
#[test]
fn grades_of_groups_and_of_the_timeline_follow() {
    let r = Rig::new("groups", (3840, 2160));
    let seq = r.seq();
    let a = r.place(0, "V1", &[]);
    let blur = |p: &mut Project| {
        let mut n = Node { id: p.new_id(), ..Default::default() };
        n.params.set(schemas::node(), "blur", at(40.0), None).unwrap();
        Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }))
    };
    r.edit(|p| {
        let id = p.new_id();
        let g = GradeGroup { id, name: "g".into(), pre: blur(p), post: blur(p), ..Default::default() };
        p.groups.push(g);
        p.clip_mut(seq, a).unwrap().group = id;
        let g = blur(p);
        p.seq_mut(seq).unwrap().grade = g
    });
    let of = |g: &Option<Arc<Grade>>| g.as_ref().unwrap().nodes[0].params.float(schemas::node(), "blur", Time::ZERO);
    let before = r.shot(seq, 0.5, 480, 270);
    let o = r.resize(1920, 1080);
    let p = r.app.project();
    assert_eq!((of(&p.groups[0].pre), of(&p.groups[0].post), of(&p.seq(seq).unwrap().grade)), (20.0, 20.0, 20.0));
    assert_eq!((&o["followed"]["clips"], &o["followed"]["left"]), (&json!(1), &json!([])), "{o}");
    alike("group", &before, &r.shot(seq, 0.5, 480, 270));
    // used elsewhere
    r.edit(|p| {
        let i = edit::new_sequence(p, "other", FrameRate::new(25, 1), 1920, 1080, 1, 0).unwrap();
        let mut c = Clip::clone(p.seq(seq).unwrap().clip(a).unwrap());
        c.id = p.new_id();
        Arc::make_mut(&mut p.seq_mut(i).unwrap().video[0]).clips = vec![Arc::new(c)];
        p.active_sequence = seq
    });
    let o = r.resize(960, 540);
    assert_eq!(of(&r.app.project().groups[0].pre), 20.0);
    assert_eq!(o["followed"]["left"], json!([{"clip": format!("clip:{a}"), "why": ["group"]}]), "{o}");
}
/// A project from before: nothing changes at loading.
#[test]
fn opening_changes_nothing() {
    let r = Rig::new("opening", (3840, 2160));
    r.place(0, "V1", &[("position", [1200.0, -600.0, 0.0, 0.0])]);
    let f = r.dir.join("film.pounce");
    r.ok("project", json!({"op": "save_as", "path": f}));
    let text = std::fs::read_to_string(&f).unwrap();
    assert!(!text.contains("\"frame\""), "nothing new in a file that has no stills");
    let o = r.ok("project", json!({"op": "open", "path": f}));
    assert!(o["followed"].is_null() && o["notes"].is_null() && !r.app.engine.doc.dirty(), "{o}");
    r.ok("marker", json!({"op": "add", "at": "1s"}));
    r.ok("history", json!({"op": "undo"}));
    r.ok("project", json!({"op": "save"}));
    assert_eq!(std::fs::read_to_string(&f).unwrap(), text);
    // the first footage decides the size of an empty timeline: nothing to follow
    r.ok("project", json!({"op": "new", "name": "x", "discard": true}));
    r.ok("timeline", json!({"op": "create", "name": "auto"}));
    let o = r.ok("media_import", json!({"paths": [r.dir.join("wide.png")]}));
    let id = o["imported"][0]["id"].clone();
    let o = r.ok("place", json!({"source": {"media": id, "duration": "2s"}}));
    assert!(o["followed"].is_null(), "{o}");
}
/// Nobody sets the size of a timeline another way: what is in it would not follow.
#[test]
fn there_is_one_place_that_sets_a_size() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    // repairs, new timelines, and documents of others that are read
    let may = ["model/src/edit/refit.rs", "model/src/edit/nest.rs", "model/src/load.rs", "model/src/validate.rs", "interchange/src/build.rs"];
    let mut found = vec![];
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() { walk(&p, out) } else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
        }
    }
    let mut files = vec![];
    for c in ["model", "commands", "views", "engine", "interchange", "mcp", "pounce"] {
        walk(&root.join(c).join("src"), &mut files)
    }
    assert!(files.len() > 200);
    let set = |l: &str| {
        let l = l.split("//").next().unwrap_or("").replace(' ', "");
        let plain = ["s.width=", "seq.width=", "sequence.width=", "s.height=", "seq.height=", "q.width=", "q.height="].iter().any(|k| l.find(k).is_some_and(|i| l.as_bytes().get(i + k.len()) != Some(&b'=') && !l[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_')));
        let both = ["s", "seq", "q", "sequence"].iter().any(|n| ["", ",s.auto"].iter().any(|x| l.contains(&format!("({n}.width,{n}.height{x})="))) && !l.contains("==") && !l.contains("!="));
        plain || both
    };
    assert!(set("                \"size\" => (s.width, s.height, s.auto) = (x[0] as u32 & !1, x[1] as u32 & !1, false),") && set("s.width = 5;") && !set("if s.width == 5") && !set("self.tl.width = 5"));
    for f in files {
        let name = f.strip_prefix(&root).unwrap().to_string_lossy().into_owned();
        if may.contains(&name.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        let body = text.split("#[cfg(test)]").next().unwrap();
        found.extend(body.lines().filter(|l| set(l)).map(|l| format!("{name}: {}", l.trim())));
    }
    assert!(found.is_empty(), "pn_model::edit::resize is the place: {found:#?}");
}
