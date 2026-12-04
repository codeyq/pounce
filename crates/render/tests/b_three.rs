//! Space in compositions (comp-3d-scene, comp-3d-materials): cameras against the projection in numbers, light against closed forms, stored pictures.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use pn_three::brdf;
use pn_three::math::{self, Camera, M34};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

const W: usize = 320;
const H: usize = 180;
const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");

fn add(p: &mut Project, comp: Id, kind: &str, v: Value) -> Id {
    let mut params = ParamSet::default();
    let k = comp_kinds::kind(kind).unwrap_or_else(|| panic!("{kind}"));
    for (id, x) in v.as_object().into_iter().flatten() {
        params.set_json(k.schema, id, x, None).unwrap_or_else(|e| panic!("{kind}.{id}: {e}"))
    }
    add_comp_node(p, comp, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
}
fn wire(p: &mut Project, comp: Id, from: Id, to: Id, port: &str) {
    let i = p.comp(comp).unwrap().find(to).unwrap().info().unwrap().port_named(port).unwrap();
    connect_comp_nodes(p, comp, from, to, i).unwrap()
}
fn out(p: &mut Project, comp: Id, node: Id) {
    connect_comp_nodes(p, comp, node, 0, 0).unwrap()
}
/// Things joined, and a picture of them.
fn scene(p: &mut Project, g: Id, things: &[Id], v: Value) -> Id {
    let m = add(p, g, "3d.merge", json!({}));
    for (i, t) in things.iter().enumerate() {
        connect_comp_nodes(p, g, *t, m, i).unwrap()
    }
    let r = add(p, g, "3d.render", v);
    wire(p, g, m, r, "scene");
    out(p, g, r);
    r
}
fn keys(p: &mut Project, g: Id, n: Id, param: &str, k: &[(f64, [f32; 4])]) {
    mutate_comp(p, g, |_, c| {
        let x = c.find_mut(n).unwrap();
        let s = x.schema().unwrap();
        x.params.set_keys(s, param, k.iter().map(|(t, v)| Keyframe { interp: Interp::Linear, ..Keyframe::vec(Time::from_secs(*t), *v) }).collect())
    })
    .unwrap()
}
struct Film(ProjectRef, SequenceRef, FrameRef);
fn picture(w: usize, h: usize) -> FrameRef {
    frame_rgba(&Pic::from_fn(w, h, |_, _, i, j| {
        let k = ((i * 7 + j * 13) % 17) as f32 / 17.0;
        match (i < w as i32 / 2, j < h as i32 / 2) {
            (true, true) => [1.0, k, 0.0, 1.0],
            (false, true) => [0.0, 1.0, k, 1.0],
            (true, false) => [k, 0.0, 1.0, 1.0],
            _ => [1.0, 1.0, k, 1.0],
        }
    }))
}
fn film(w: usize, h: usize, graph: impl FnOnce(&mut Project, Id, Id)) -> Film {
    let (p, s) = Setup::space(w as u32, h as u32, "rec709").build();
    let mut p = Project::clone(&p);
    let sid = s.id;
    let clip = s.video[0].clips[0].id;
    let (_, comp) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
    let loader = p.comp(comp).unwrap().nodes[0].id;
    graph(&mut p, comp, loader);
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    Film(p, s, picture(w, h))
}
impl Film {
    fn plan(&self, t: f64) -> Plan {
        Plan::build(&self.0, &self.1, self.1.rate.snap_down(Time::from_secs(t)), &RenderOpts { transparent: true, ..opts(self.1.width, self.1.height) })
    }
    fn told(&self, t: f64) -> (Pic, Vec<String>) {
        let f = self.2.clone();
        let (p, i) = render_info(&self.plan(t), &move |_: &Need| Some(f.clone()));
        (p, i.warnings.into_iter().map(|w| w.to_string()).collect())
    }
    fn at(&self, t: f64) -> Pic {
        let (p, w) = self.told(t);
        assert!(w.is_empty(), "{w:?}");
        p
    }
    /// Linear light of an opaque pixel.
    fn light(&self, p: &Pic, x: usize, y: usize) -> [f64; 3] {
        let c = p.at(x, y);
        let tf = pn_color::space("rec709").tf;
        let tf = if tf == pn_color::Transfer::Linear { tf } else { self.plan(0.0).out.tf };
        [0, 1, 2].map(|k| tf.decode(c[k] as f64))
    }
}
/// Where the coverage of a picture is, and how much of it there is.
fn middle(p: &Pic) -> ([f64; 2], f64) {
    let (mut s, mut m) = (0.0, [0.0; 2]);
    for (i, c) in p.px.iter().enumerate() {
        let v = c[3] as f64;
        s += v;
        m[0] += v * ((i % p.w) as f64 + 0.5);
        m[1] += v * ((i / p.w) as f64 + 0.5)
    }
    ([m[0] / s.max(1e-9), m[1] / s.max(1e-9)], s)
}
/// A picture on a plane that stands where the frame is is that picture.
#[test]
fn a_plane_at_rest_is_its_picture() {
    let f = film(W, H, |p, g, l| {
        let i = add(p, g, "3d.image", json!({}));
        wire(p, g, l, i, "image");
        scene(p, g, &[i], json!({}));
    });
    let g = film(W, H, |p, g, l| out(p, g, l));
    let (a, b) = (f.at(0.0), g.at(0.0));
    let off: Vec<(usize, f32)> = (0..W * H).map(|i| (i, (0..4).map(|k| (a.px[i][k] - b.px[i][k]).abs()).fold(0.0, f32::max))).filter(|x| x.1 > 2e-3).collect();
    assert!(off.is_empty(), "{} pixels: {:?}", off.len(), off.iter().take(5).map(|(i, d)| (i % W, i / W, *d, a.px[*i], b.px[*i])).collect::<Vec<_>>())
}
fn sees(f: &Film) -> Pic {
    f.at(0.0)
}
/// Every camera sees a place where the projection says: turned, moved, aimed, with another lens, shifted, without perspective; as large as it is.
#[test]
fn cameras_are_their_projection() {
    let places = [[0.0, 0.0, 0.0], [300.0, -100.0, 200.0], [-420.0, 180.0, -300.0], [100.0, 200.0, 900.0]];
    let home = math::home(40.0);
    let cams: Vec<(Value, Camera)> = vec![
        (json!({}), Camera::default()),
        (json!({"fov": 60}), Camera { fov: 60.0, ..Default::default() }),
        (json!({"position": [200, -100, -1200], "turn": [5, -12, 20]}), Camera { place: M34::moved([200., -100., -1200.]).mul(&M34::turned([5., -12., 20.])), ..Default::default() }),
        (json!({"position": [900, -300, -1200], "aim": true, "target": [0, 50, 100]}), Camera { place: M34::moved([900., -300., -1200.]).mul(&math::looking([-900., 350., 1300.])), ..Default::default() }),
        (json!({"shift": [0.2, -0.1]}), Camera { shift: [0.2, -0.1], ..Default::default() }),
        (json!({"type": "orthographic", "height": 1500, "position": [50, 20, -2000], "turn": [10, 15, 0]}), Camera { flat: Some(1500.0), place: M34::moved([50., 20., -2000.]).mul(&M34::turned([10., 15., 0.])), ..Default::default() }),
    ];
    let mut checked = 0;
    for (v, cam) in cams {
        for at in places {
            let Some((seen, z)) = cam.seen(at) else { continue };
            let want = cam.pixel(at, [W as f64, H as f64]).unwrap();
            let r = 30.0;
            let px = r * 0.5 / cam.half() * H as f64 / cam.flat.map_or(z, |_| 1.0);
            if want[0] < px + 2.0 || want[1] < px + 2.0 || want[0] > W as f64 - px - 2.0 || want[1] > H as f64 - px - 2.0 {
                continue;
            }
            // a disc that faces the camera
            let turn = cam.place;
            let f = film(W, H, |p, g, _| {
                let o = add(p, g, "3d.shape", json!({"shape": "sphere", "size": [r * 2.0, r * 2.0, r * 2.0], "position": at}));
                let c = add(p, g, "3d.camera", v.clone());
                let m = add(p, g, "mat.plain", json!({}));
                wire(p, g, m, o, "material");
                scene(p, g, &[o, c], json!({"samples": 64}));
            });
            let _ = turn;
            let pic = sees(&f);
            let (m, a) = middle(&pic);
            // (a ball off the axis is an ellipse whose middle lies a little farther out: less than its size times the angle squared)
            let off = seen[0].hypot(seen[1]);
            let slack = 0.12 + px * 0.12 * off;
            assert!((m[0] - want[0]).abs() < slack && (m[1] - want[1]).abs() < slack, "{v} {at:?}: {m:?} {want:?}");
            let area = std::f64::consts::PI * px * px;
            assert!((a / area - 1.0).abs() < 0.03 + off * off, "{v} {at:?}: {a} {area}");
            checked += 1
        }
    }
    assert!(checked >= 15, "{checked}");
    assert!((home - 1483.64).abs() < 0.01);
    // a camera of its own port is the one that is used, and the first of several in a scene
    let f = film(W, H, |p, g, _| {
        let o = add(p, g, "3d.shape", json!({"shape": "sphere", "size": [60, 60, 60]}));
        let a = add(p, g, "3d.camera", json!({"position": [300, 0, -1483.64]}));
        let b = add(p, g, "3d.camera", json!({"position": [-300, 0, -1483.64]}));
        let r = scene(p, g, &[o, a], json!({}));
        wire(p, g, b, r, "camera");
    });
    assert!((middle(&sees(&f)).0[0] - 210.0).abs() < 0.5, "{:?}", middle(&sees(&f)));
    // what is nearer than the camera's nearest or farther than its farthest is not seen
    for v in [json!({"near": 1600}), json!({"far": 1300})] {
        let f = film(W, H, |p, g, _| {
            let o = add(p, g, "3d.shape", json!({"shape": "cube"}));
            let c = add(p, g, "3d.camera", v.clone());
            scene(p, g, &[o, c], json!({}));
        });
        assert!(middle(&sees(&f)).1 == 0.0 || v["near"] == 1600 && middle(&sees(&f)).1 < 2500.0, "{v}")
    }
}
/// Edges cover as much of a pixel as they do: the whole of a turned plane, and pixels along an edge.
#[test]
fn edges_are_as_much_as_they_cover() {
    for (turn, w, h) in [(0.0f64, 600.0, 300.0), (17.0, 600.0, 300.0), (45.0, 500.0, 500.0)] {
        let f = film(W, H, |p, g, _| {
            let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [w, h, 1], "turn": [0, 0, turn], "position": [13, 7, 0]}));
            let m = add(p, g, "mat.plain", json!({}));
            wire(p, g, m, o, "material");
            scene(p, g, &[o], json!({"samples": 64}));
        });
        let pic = sees(&f);
        let want = w * h / 36.0;
        let (_, a) = middle(&pic);
        assert!((a / want - 1.0).abs() < 2e-3, "{turn}: {a} {want}");
        // each pixel by itself: the share of it that lies in the rectangle, counted finely
        let (s, c) = turn.to_radians().sin_cos();
        let inside = |x: f64, y: f64| {
            let (x, y) = (x * 6.0 - 960.0 - 13.0, y * 6.0 - 540.0 - 7.0);
            (x * c + y * s).abs() <= w / 2.0 && (-x * s + y * c).abs() <= h / 2.0
        };
        let mut worst = 0.0f64;
        for y in 0..H {
            for x in 0..W {
                let want = (0..256).filter(|i| inside(x as f64 + ((i % 16) as f64 + 0.5) / 16.0, y as f64 + ((i / 16) as f64 + 0.5) / 16.0)).count() as f64 / 256.0;
                worst = worst.max((pic.at(x, y)[3] as f64 - want).abs())
            }
        }
        assert!(worst < 0.09, "{turn}: {worst}")
    }
}
/// Out of focus a point is the disc of the thin lens.
#[test]
fn what_is_out_of_focus_is_the_disc_of_the_lens() {
    for (z, focus, lens) in [(600.0, 1483.64, 120.0), (-500.0, 1483.64, 90.0), (0.0, 3000.0, 100.0), (0.0, 1483.64, 200.0)] {
        let cam = Camera { focus, lens, ..Default::default() };
        let d = cam.disc(1483.64 + z) * H as f64;
        let r = 6.0f64;
        let f = film(W, H, |p, g, _| {
            let o = add(p, g, "3d.shape", json!({"shape": "disc", "size": [r * 2.0, r * 2.0, 1], "position": [0, 0, z]}));
            let m = add(p, g, "mat.plain", json!({}));
            wire(p, g, m, o, "material");
            let c = add(p, g, "3d.camera", json!({"lens": lens, "focus": focus}));
            scene(p, g, &[o, c], json!({"samples": 1024}));
        });
        let pic = sees(&f);
        // its spread: that of a disc and of the dot
        let (m, a) = middle(&pic);
        let mut s = 0.0;
        for (i, c) in pic.px.iter().enumerate() {
            s += c[3] as f64 * (((i % W) as f64 + 0.5 - m[0]).powi(2) + ((i / W) as f64 + 0.5 - m[1]).powi(2))
        }
        let dot = r * 1483.64 / (1483.64 + z) / 6.0;
        // variance of a disc of radius r over both axes: r²/2; of the pixel: 1/6
        let want = (d * 0.5).powi(2) / 2.0 + dot * dot / 2.0 + 1.0 / 6.0;
        assert!(d < 1e-3 && s / a < 1.0 || (s / a / want - 1.0).abs() < 0.06 || (s / a - want).abs() < 0.05, "{z} {focus} {lens}: {} {want}", s / a);
        // and as much light as without
        let area = std::f64::consts::PI * dot * dot;
        assert!((a / area - 1.0).abs() < 0.06, "{a} {area}");
    }
    // the depth of field off: as sharp as it is
    let f = |on: bool| {
        film(W, H, |p, g, l| {
            let o = add(p, g, "3d.image", json!({"position": [0, 0, 800]}));
            wire(p, g, l, o, "image");
            let c = add(p, g, "3d.camera", json!({"lens": 200}));
            scene(p, g, &[o, c], json!({"depth": on}));
        })
        .at(0.0)
    };
    assert!(psnr(&f(true), &f(false)) < 25.0)
}
/// A plane that moves covers every pixel for as long as it is over it: things, cameras, lights.
#[test]
fn what_moves_is_where_it_is_within_the_shutter() {
    // 24 fps: 240 px@1080 of a frame are 40 px here; half of them while the shutter is open
    for camera in [false, true] {
        let f = film(W, H, |p, g, _| {
            let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [600, 600, 1]}));
            let m = add(p, g, "mat.plain", json!({}));
            wire(p, g, m, o, "material");
            let rate = p.sequences.values().next().unwrap().rate.frame_dur().secs();
            let v = (240.0 / rate) as f32;
            let c = add(p, g, "3d.camera", json!({}));
            let t = 1.0;
            match camera {
                false => keys(p, g, o, "position", &[(0.0, [-v * t, 0.0, 0.0, 0.0]), (2.0, [v * t, 0.0, 0.0, 0.0])]),
                true => keys(p, g, c, "position", &[(0.0, [-v * t, 0.0, -1483.64, 0.0]), (2.0, [v * t, 0.0, -1483.64, 0.0])]),
            }
            scene(p, g, &[o, c], json!({"shutter": 0.5, "samples": 256, "moments": 64}));
        });
        let at = f.1.rate.snap_down(Time::from_secs(1.0)).secs();
        let pic = f.at(1.0);
        let mid = 160.0 + (at - 1.0) / f.1.rate.frame_dur().secs() * 40.0 * if camera { -1.0 } else { 1.0 };
        for x in 60..260 {
            // a box of 100 px, 20 px wide edges
            let d = (x as f64 + 0.5 - mid).abs();
            let want = ((60.0 - d) / 20.0).clamp(0.0, 1.0);
            let got = pic.at(x, 90)[3] as f64;
            assert!((got - want).abs() < 0.04, "{camera} {x}: {got} {want}")
        }
    }
    // without a shutter it stands
    let f = film(W, H, |p, g, _| {
        let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [600, 600, 1]}));
        keys(p, g, o, "position", &[(0.0, [-600.0, 0.0, 0.0, 0.0]), (2.0, [600.0, 0.0, 0.0, 0.0])]);
        scene(p, g, &[o], json!({}));
    });
    let (_, a) = middle(&f.at(1.0));
    assert!((a - 10000.0).abs() < 30.0 && f.at(1.0).px.iter().filter(|c| c[3] > 0.02 && c[3] < 0.98).count() < 210)
}
/// A light that is there for half of the shutter gives half of its light.
#[test]
fn a_light_that_comes_within_the_shutter_is_there_for_its_part() {
    let f = film(W, H, |p, g, _| {
        let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [4000, 4000, 1]}));
        let m = add(p, g, "mat.pbr", json!({"color": "#ffffff", "ior": 1, "rough": 100}));
        wire(p, g, m, o, "material");
        let l = add(p, g, "3d.light", json!({"type": "ambient", "intensity": 0.5}));
        let on = add(p, g, "3d.merge", json!({}));
        connect_comp_nodes(p, g, l, on, 0).unwrap();
        let at = p.sequences.values().next().unwrap().rate.snap_down(Time::from_secs(1.0));
        mutate_comp(p, g, |_, c| {
            let x = c.find_mut(on).unwrap();
            let s = x.schema().unwrap();
            x.params.set_keys(s, "show", [(Time::ZERO, 0.0), (at, 1.0)].map(|(t, v)| Keyframe { interp: Interp::Hold, ..Keyframe::vec(t, [v, 0.0, 0.0, 0.0]) }).to_vec())
        })
        .unwrap();
        scene(p, g, &[o, on], json!({"shutter": 1.0, "samples": 64, "moments": 16, "ambient": "#000000", "default_light": false}));
    });
    let (a, b, c) = (f.at(0.5).at(160, 90)[0], f.at(1.0).at(160, 90)[0], f.at(1.5).at(160, 90)[0]);
    let l = |v: f32| (v as f64).powf(2.4);
    assert!(a < 0.01 && (l(c) - 0.5).abs() < 0.02 && (l(b) - 0.25).abs() < 0.02, "{a} {b} {c}")
}
/// A floor seen from straight above, what stands over it, and what lights them.
fn from_above(p: &mut Project, g: Id, things: &[Id], light: &[Id], v: Value) -> Id {
    let floor = add(p, g, "3d.shape", json!({"shape": "plane", "size": [4000, 4000, 1], "color": "#ffffff"}));
    let m = add(p, g, "mat.pbr", json!({"color": "#ffffff", "ior": 1, "rough": 100}));
    wire(p, g, m, floor, "material");
    let mut all = vec![floor];
    all.extend(things);
    all.extend(light);
    scene(p, g, &all, v)
}
/// Light on a matt surface is the cosine of its angle; it falls off as it says, a cone ends where it ends; shadows lie where the light does not come.
#[test]
fn light_and_shadow_are_where_geometry_says() {
    // a sun at several angles
    for deg in [0.0f64, 30.0, 60.0, 80.0] {
        let f = film(W, H, |p, g, _| {
            let (s, c) = deg.to_radians().sin_cos();
            let l = add(p, g, "3d.light", json!({"type": "sun", "position": [s * 1000.0, 0, -c * 1000.0], "intensity": 0.8}));
            from_above(p, g, &[], &[l], json!({}));
        });
        let got = f.light(&f.at(0.0), 160, 90)[1];
        let want = 0.8 * deg.to_radians().cos();
        assert!((got - want).abs() < 4e-3, "{deg}: {got} {want}")
    }
    // a point light: the cosine and the falloff at every distance
    for (fall, k) in [("none", 0), ("linear", 1), ("square", 2)] {
        let f = film(W, H, |p, g, _| {
            let l = add(p, g, "3d.light", json!({"type": "point", "position": [0, 0, -400], "falloff": fall, "reach": 400, "intensity": 0.9}));
            from_above(p, g, &[], &[l], json!({}));
        });
        let pic = f.at(0.0);
        for x in [160, 200, 260, 310] {
            let d = (x as f64 + 0.5 - 160.0) * 6.0;
            let far = d.hypot(400.0).hypot(3.0);
            let want = 0.9 * 400.0 / far * (400.0 / far).powi(k);
            let got = f.light(&pic, x, 90)[0];
            assert!((got - want).abs() < 5e-3, "{fall} {x}: {got} {want}")
        }
    }
    // a spot: full inside, nothing outside, its rim at half its cone
    let f = film(W, H, |p, g, _| {
        let l = add(p, g, "3d.light", json!({"type": "spot", "position": [0, 0, -600], "target": [0, 0, 0], "cone": 60, "soft": 0, "intensity": 1}));
        from_above(p, g, &[], &[l], json!({}));
    });
    let pic = f.at(0.0);
    let rim = 160.0 + 600.0 * 30f64.to_radians().tan() / 6.0;
    let last = (160..W).filter(|x| f.light(&pic, *x, 90)[0] > 0.2).max().unwrap() as f64;
    assert!((last - rim).abs() < 1.5, "{last} {rim}");
    assert!(f.light(&pic, 300, 90)[0] < 1e-3);
    // the shadow of a disc under a point light is a disc, larger by the distances; as dark as its density
    let shadow = |size: f64, density: f64, on: bool| {
        film(W, H, |p, g, _| {
            let o = add(p, g, "3d.shape", json!({"shape": "disc", "size": [200, 200, 1], "position": [0, 0, -300]}));
            let hide = add(p, g, "3d.material", json!({"seen": false}));
            wire(p, g, o, hide, "scene");
            let l = add(p, g, "3d.light", json!({"type": "point", "position": [0, 0, -900], "size": size, "density": density}));
            from_above(p, g, &[hide], &[l], json!({"samples": 256, "shadows": on}));
        })
    };
    let f = shadow(0.0, 100.0, true);
    let pic = f.at(0.0);
    // 100 px of radius at 600 from the light are 150 at 900: 25 px
    let dark = (0..W * H).filter(|i| f.light(&pic, i % W, i / W)[0] < 0.4).count() as f64;
    let want = std::f64::consts::PI * 625.0;
    assert!((dark / want - 1.0).abs() < 0.03, "{dark} {want}");
    assert!(f.light(&pic, 160, 90)[0] < 1e-3 && f.light(&pic, 160 + 28, 90)[0] > 0.9);
    let f = shadow(0.0, 40.0, true);
    let got = f.light(&f.at(0.0), 160, 90)[0];
    assert!((got - 0.6).abs() < 0.01, "{got}");
    let f = shadow(0.0, 100.0, false);
    assert!(f.light(&f.at(0.0), 160, 90)[0] > 0.98);
    // a large light: between full shadow and full light as much as is seen of it. Along x a disc of radius 100 hides a disc of radius 60 behind it
    let f = shadow(120.0, 100.0, true);
    let pic = f.at(0.0);
    for x in [160, 170, 180, 185, 190, 195, 200, 210] {
        // from the floor at d the middle of the hiding disc is seen at 1.5 times... on the plane of the light: the disc is 150·... projected
        let d = (x as f64 + 0.5 - 160.0) * 6.0;
        // rays from the floor through the disc at z 300 reach z 900: x = d + (c - d) * 3
        let (mid, r) = (d + (0.0 - d) * 3.0, 300.0);
        let hid = lens_area(mid.abs(), r, 60.0) / (std::f64::consts::PI * 3600.0);
        let cos = 900.0 / d.hypot(900.0);
        let got = f.light(&pic, x, 90)[0] / cos;
        assert!((got - (1.0 - hid)).abs() < 0.05, "{x}: {got} {}", 1.0 - hid)
    }
    // light from everywhere, as much as it is
    let f = film(W, H, |p, g, _| {
        let l = add(p, g, "3d.light", json!({"type": "ambient", "intensity": 0.3}));
        from_above(p, g, &[], &[l], json!({}));
    });
    assert!((f.light(&f.at(0.0), 50, 50)[2] - 0.3).abs() < 3e-3);
    // a wall that lets half of the light through
    let f = film(W, H, |p, g, _| {
        let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [900, 900, 1], "position": [0, 0, -500], "opacity": 50}));
        let hide = add(p, g, "3d.material", json!({"seen": false}));
        wire(p, g, o, hide, "scene");
        let l = add(p, g, "3d.light", json!({"type": "sun", "position": [0, 0, -1000]}));
        from_above(p, g, &[hide], &[l], json!({}));
    });
    let got = f.light(&f.at(0.0), 160, 90)[0];
    assert!((got - 0.5).abs() < 5e-3, "{got}");
}
/// What two discs whose middles are `d` apart share.
fn lens_area(d: f64, a: f64, b: f64) -> f64 {
    use std::f64::consts::PI;
    if d >= a + b {
        return 0.0;
    }
    if d <= (a - b).abs() {
        return PI * a.min(b).powi(2);
    }
    let x = ((d * d + a * a - b * b) / (2.0 * d * a)).acos();
    let y = ((d * d + b * b - a * a) / (2.0 * d * b)).acos();
    a * a * (x - (2.0 * x).sin() / 2.0) + b * b * (y - (2.0 * y).sin() / 2.0)
}
/// The white furnace: a white thing in white surroundings is not seen. Nothing reflects more than there is, at any roughness, for both kinds of material.
#[test]
fn white_things_in_white_light_are_white() {
    for (rough, metal, ior) in [(0.0, 0.0, 1.5), (30.0, 0.0, 1.5), (60.0, 0.0, 1.5), (100.0, 0.0, 1.5), (0.0, 100.0, 1.5), (40.0, 100.0, 1.5), (100.0, 100.0, 1.5), (50.0, 50.0, 1.5), (100.0, 0.0, 1.0)] {
        let f = film(W, H, |p, g, _| {
            let o = add(p, g, "3d.shape", json!({"shape": "sphere", "size": [900, 900, 900], "segments": 256}));
            let m = add(p, g, "mat.pbr", json!({"color": "#ffffff", "rough": rough, "metal": metal, "ior": ior}));
            wire(p, g, m, o, "material");
            let s = add(p, g, "3d.sky", json!({"intensity": 0.5, "seen": true}));
            scene(p, g, &[o, s], json!({"samples": 256}));
        });
        let pic = f.at(0.0);
        for (x, y) in [(160, 90), (190, 90), (220, 90), (160, 30), (228, 95), (10, 10)] {
            let v = f.light(&pic, x, y)[1] / 0.5;
            let least = if x == 10 { 0.999 } else { 0.96 };
            assert!(v < 1.02 && v > least, "rough {rough} metal {metal} ior {ior} at {x} {y}: {v}")
        }
    }
}
/// Known values: a plane seen and lit at angles reflects what its formula says.
#[test]
fn materials_are_their_formula() {
    let lit = |mat: &str, v: Value, eye: f64, sun: f64| {
        let f = film(W, H, |p, g, _| {
            let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [6000, 6000, 1]}));
            let m = add(p, g, mat, v.clone());
            wire(p, g, m, o, "material");
            let (s, c) = eye.to_radians().sin_cos();
            let cam = add(p, g, "3d.camera", json!({"fov": 1, "aim": true, "position": [s * 4000.0, 0, -c * 4000.0]}));
            let (s, c) = sun.to_radians().sin_cos();
            let l = add(p, g, "3d.light", json!({"type": "sun", "position": [-s * 1000.0, 0, -c * 1000.0], "intensity": 0.25}));
            scene(p, g, &[o, cam, l], json!({"bounces": 0}));
        });
        f.light(&f.at(0.0), 160, 90)[1] / 0.25
    };
    let n = [0.0, 0.0, 1.0];
    let dir = |a: f64, side: f64| [a.to_radians().sin() * side, 0.0, a.to_radians().cos()];
    for (eye, sun) in [(0.0f64, 0.0f64), (30.0, 10.0), (45.0, 45.0), (60.0, 30.0), (20.0, 70.0)] {
        let (v, l) = (dir(eye, 1.0), dir(sun, -1.0));
        let cos = l[2];
        for (rough, metal, ior) in [(100.0, 0.0, 1.5), (60.0, 0.0, 1.5), (40.0, 100.0, 1.5), (80.0, 100.0, 1.5), (70.0, 30.0, 1.8)] {
            let f0 = ((ior - 1.0) / (ior + 1.0f64)).powi(2);
            let m = brdf::Pbr { color: 0.5, metal: metal / 100.0, rough: rough / 100.0, f0 };
            let want = m.f(n, l, v) * std::f64::consts::PI * cos;
            // sRGB bc is 0.5029: the colour that is set is the one that is computed
            let c = pn_color::Transfer::Srgb.encode(0.5);
            let got = lit("mat.pbr", json!({"color": [c, c, c, 1], "rough": rough, "metal": metal, "ior": ior}), eye, sun);
            assert!((got - want).abs() < 0.012 * want.max(0.3), "pbr {rough} {metal} {ior} at {eye} {sun}: {got} {want}")
        }
        let c = pn_color::Transfer::Srgb.encode(0.4);
        for e in [8.0, 40.0] {
            let h = math::unit(math::add(l, v));
            let r = [-l[0], -l[1], l[2]];
            let want = (0.4 + 0.3 * std::f64::consts::PI * brdf::blinn(h[2], e)) * cos;
            let got = lit("mat.blinn", json!({"color": [c, c, c, 1], "amount": 30, "exponent": e}), eye, sun);
            assert!((got - want).abs() < 0.012 * want.max(0.3), "blinn {e} at {eye} {sun}: {got} {want}");
            let want = (0.4 + 0.3 * std::f64::consts::PI * brdf::phong(math::dot(r, v), e)) * cos;
            let got = lit("mat.phong", json!({"color": [c, c, c, 1], "amount": 30, "exponent": e}), eye, sun);
            assert!((got - want).abs() < 0.012 * want.max(0.3), "phong {e} at {eye} {sun}: {got} {want}");
        }
    }
}

/// Pictures on a thing lie where texture places say, through what a map does to them; what is beyond them is what is chosen.
#[test]
fn pictures_lie_where_their_places_say() {
    // a plane of the size of the frame at rest, with a picture through a material
    let shot = |map: Option<Value>| {
        film(W, H, |p, g, l| {
            let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [1920, 1080, 1]}));
            let m = add(p, g, "mat.plain", json!({}));
            wire(p, g, l, m, "color");
            let m = match map {
                Some(v) => {
                    let x = add(p, g, "mat.map", v);
                    wire(p, g, m, x, "material");
                    x
                }
                None => m,
            };
            wire(p, g, m, o, "material");
            scene(p, g, &[o], json!({"samples": 16}));
        })
        .at(0.0)
    };
    let src = film(W, H, |p, g, l| out(p, g, l)).at(0.0);
    let near = |a: V4, b: V4| (0..3).all(|k| (a[k] - b[k]).abs() < 0.02);
    let plain = shot(None);
    assert!((0..W * H).filter(|i| !near(plain.px[*i], src.px[*i])).count() < 20);
    // moved by a quarter to the right: wrapped round
    let moved = shot(Some(json!({"offset": [0.25, 0.0]})));
    assert!((0..W * H).filter(|i| !near(moved.px[*i], src.at((i % W + W - 80) % W, i / W))).count() < 40);
    // clamped, and not there
    let cl = shot(Some(json!({"offset": [0.25, 0.0], "wrap": "clamp"})));
    assert!(near(cl.at(30, 100), src.at(0, 100)), "{:?} {:?}", cl.at(30, 100), src.at(0, 100));
    let none = shot(Some(json!({"offset": [0.25, 0.0], "wrap": "transparent"})));
    assert!(none.at(30, 100)[3] < 0.01 && none.at(120, 100)[3] > 0.99);
    let mir = shot(Some(json!({"offset": [0.25, 0.0], "wrap": "mirror"})));
    assert!(near(mir.at(30, 100), src.at(49, 100)), "{:?} {:?}", mir.at(30, 100), src.at(49, 100));
    // twice as often about the middle: the colour of a field far from its edge
    let twice = shot(Some(json!({"repeat": [2, 2]})));
    let field = |p: &Pic, x: usize, y: usize| [0, 1, 2].map(|k| (p.at(x, y)[k] > 0.97) as u8);
    for (x, y) in [(20, 20), (100, 70), (250, 160)] {
        // (the pattern takes other places: only which of the full channels)
        let q = (((x as f64 + 0.5 - 160.0) * 2.0 + 160.0).rem_euclid(320.0) as usize, ((y as f64 + 0.5 - 90.0) * 2.0 + 90.0).rem_euclid(180.0) as usize);
        let (a, b) = (field(&twice, x, y), field(&src, q.0, q.1));
        assert!(a == b, "{x} {y}: {a:?} {b:?}")
    }
    // turned by half: the other corner
    let turned = shot(Some(json!({"rotation": 180})));
    assert!((0..W * H).filter(|i| !near(turned.px[*i], src.at(W - 1 - i % W, H - 1 - i / W))).count() < 40);
    // by places in space: from in front, as large as it says, whatever the thing is turned about z
    for map in ["front", "screen"] {
        let f = film(W, H, |p, g, l| {
            let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [1400, 900, 1], "turn": [0, 0, 31]}));
            let m = add(p, g, "mat.plain", json!({}));
            wire(p, g, l, m, "color");
            let x = add(p, g, "mat.map", json!({"mapping": map, "size": [1920, 1080]}));
            wire(p, g, m, x, "material");
            wire(p, g, x, o, "material");
            scene(p, g, &[o], json!({"samples": 16}));
        });
        let pic = f.at(0.0);
        let wrong = (0..W * H).filter(|i| pic.px[*i][3] > 0.999 && !near(pic.px[*i], src.px[*i])).count();
        assert!(pic.px.iter().filter(|c| c[3] > 0.999).count() > 25000 && wrong < 60, "{map}: {wrong}")
    }
    // round a ball and round a tube, and on the sides of a box: the middle of the picture is in front
    for (map, shape) in [("sphere", "sphere"), ("cylinder", "cylinder"), ("uv", "sphere")] {
        let f = film(W, H, |p, g, l| {
            let o = add(p, g, "3d.shape", json!({"shape": shape, "size": [600, 600, 600]}));
            let m = add(p, g, "mat.plain", json!({}));
            wire(p, g, l, m, "color");
            let x = add(p, g, "mat.map", json!({"mapping": map, "size": [600, 600]}));
            wire(p, g, m, x, "material");
            wire(p, g, x, o, "material");
            scene(p, g, &[o], json!({}));
        });
        let pic = f.at(0.0);
        // left of the middle is left of the picture's middle, above it above
        for (x, y, q) in [(150, 80, (80, 45)), (170, 80, (240, 45)), (150, 100, (80, 135)), (170, 100, (240, 135))] {
            assert!(field(&pic, x, y) == field(&src, q.0, q.1), "{map} {shape} {x} {y}: {:?}", pic.at(x, y))
        }
    }
}
/// Round a ball the picture reaches from pole to pole: twice over the height it changes at 45 degrees.
#[test]
fn round_a_ball_it_reaches_from_pole_to_pole() {
    let f = film(W, H, |p, g, l| {
        let o = add(p, g, "3d.shape", json!({"shape": "sphere", "size": [600, 600, 600]}));
        let m = add(p, g, "mat.plain", json!({}));
        wire(p, g, l, m, "color");
        let x = add(p, g, "mat.map", json!({"mapping": "sphere", "repeat": [1, 2]}));
        wire(p, g, m, x, "material");
        wire(p, g, x, o, "material");
        scene(p, g, &[o], json!({}));
    });
    let pic = f.at(0.0);
    let at = |deg: f64| {
        let (s, c) = deg.to_radians().sin_cos();
        let d = math::home(40.0);
        // (right of the middle: green above, yellow below)
        pic.at(164, (90.0 - 300.0 * s * d / (d - 300.0 * c) / 6.0) as usize)
    };
    for deg in [52.0, 60.0, -20.0, -38.0] {
        assert!(at(deg)[0] > 0.9, "{deg}: {:?}", at(deg))
    }
    for deg in [20.0, 38.0, -52.0, -60.0] {
        assert!(at(deg)[0] < 0.1, "{deg}: {:?}", at(deg))
    }
}
/// What is projected by a camera is, seen from there, the picture, on whatever it falls; nowhere else, and not on what is hidden from it.
#[test]
fn a_projection_is_the_picture_where_it_comes_from() {
    let src = film(W, H, |p, g, l| out(p, g, l)).at(0.0);
    let shot = |eye: Value, more: Value| {
        film(W, H, |p, g, l| {
            let a = add(p, g, "3d.shape", json!({"shape": "plane", "size": [9000, 9000, 1], "position": [0, 0, 1200], "turn": [0, 30, 0]}));
            let b = add(p, g, "3d.shape", json!({"shape": "cube", "size": [300, 300, 300], "turn": [20, 30, 0]}));
            let c = add(p, g, "3d.shape", json!({"shape": "sphere", "size": [300, 300, 300], "position": [300, 100, 300]}));
            let from = add(p, g, "3d.camera", json!({"position": [-100, -50, -1400], "fov": 35}));
            let m = add(p, g, "mat.project", more);
            wire(p, g, l, m, "image");
            wire(p, g, from, m, "camera");
            for o in [a, b, c] {
                wire(p, g, m, o, "material")
            }
            let e = add(p, g, "3d.camera", eye);
            scene(p, g, &[e, a, b, c], json!({"samples": 16}));
        })
        .at(0.0)
    };
    let same = json!({"position": [-100, -50, -1400], "fov": 35});
    let pic = shot(same.clone(), json!({}));
    let wrong = (0..W * H).filter(|i| (0..4).any(|k| (pic.px[*i][k] - src.px[*i][k]).abs() > 0.03)).count();
    let some: Vec<_> = [(20, 20), (160, 90), (300, 20), (20, 160)].iter().map(|(x, y)| (pic.at(*x, *y), src.at(*x, *y))).collect();
    assert!(wrong < 160, "{wrong} {some:?}");
    // from aside: behind the box the wall has no picture; with everything let through it has
    let aside = json!({"position": [900, -50, -1200], "aim": true, "target": [0, 0, 200]});
    let (hid, all) = (shot(aside.clone(), json!({})), shot(aside, json!({"hidden": false})));
    let holes = (0..W * H).filter(|i| hid.px[*i][3] < 0.1 && all.px[*i][3] > 0.9).count();
    assert!(holes > 500, "{holes}");
    // what faces away from the projector has nothing of it, unless it is asked for
    let behind = |v: Value| {
        film(W, H, |p, g, l| {
            let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [3000, 2000, 1]}));
            let from = add(p, g, "3d.camera", json!({"position": [0, 0, 1483.64], "turn": [0, 180, 0]}));
            let m = add(p, g, "mat.project", v);
            wire(p, g, l, m, "image");
            wire(p, g, from, m, "camera");
            wire(p, g, m, o, "material");
            scene(p, g, &[o], json!({}));
        })
        .at(0.0)
    };
    assert!(behind(json!({})).px.iter().all(|c| c[3] < 0.01));
    let through = behind(json!({"backs": true, "hidden": false}));
    let off = (0..W * H).filter(|i| (0..4).any(|k| (through.px[*i][k] - src.at(W - 1 - i % W, i / W)[k]).abs() > 0.03)).count();
    assert!(off < 160, "from behind it lies the other way round: {off}");
    // as a surface that is lit it is darker in a light from the side
    let lit = shot(same, json!({"lit": true}));
    assert!(psnr(&lit, &pic) < 30.0)
}
/// A catcher is nothing but the shadow that falls on it.
#[test]
fn a_catcher_is_its_shadow() {
    let shot = |density: f64| {
        film(W, H, |p, g, _| {
            let o = add(p, g, "3d.shape", json!({"shape": "disc", "size": [300, 300, 1], "position": [0, 0, -300]}));
            let hide = add(p, g, "3d.material", json!({"seen": false}));
            wire(p, g, o, hide, "scene");
            let floor = add(p, g, "3d.shape", json!({"shape": "plane", "size": [4000, 4000, 1]}));
            let m = add(p, g, "mat.catcher", json!({"density": density}));
            wire(p, g, m, floor, "material");
            let l = add(p, g, "3d.light", json!({"type": "sun", "position": [0, 0, -1000]}));
            scene(p, g, &[floor, hide, l], json!({"samples": 64}));
        })
        .at(0.0)
    };
    for d in [100.0, 60.0] {
        let pic = shot(d);
        let (m, a) = middle(&pic);
        let want = std::f64::consts::PI * 625.0 * d / 100.0;
        assert!((m[0] - 160.0).abs() < 0.1 && (a / want - 1.0).abs() < 0.01, "{m:?} {a} {want}");
        assert!((pic.at(160, 90)[3] as f64 - d / 100.0).abs() < 1e-3 && pic.at(160, 90)[0] < 1e-3 && pic.at(60, 90)[3] < 1e-3)
    }
}
/// A mirror shows what stands in front of it where it would stand behind it.
#[test]
fn a_mirror_shows_what_stands_before_it() {
    for (mat, v) in [("mat.pbr", json!({"color": "#ffffff", "metal": 100, "rough": 0})), ("mat.blinn", json!({"color": "#000000", "amount": 100, "reflect": 100, "exponent": 4096}))] {
        let f = film(W, H, |p, g, _| {
            let wall = add(p, g, "3d.shape", json!({"shape": "plane", "size": [6000, 6000, 1], "position": [0, 0, 400]}));
            let m = add(p, g, mat, v.clone());
            wire(p, g, m, wall, "material");
            // behind the camera's back: 500 before the wall is 500 behind it
            let o = add(p, g, "3d.shape", json!({"shape": "sphere", "size": [160, 160, 160], "position": [200, -100, -100]}));
            let r = add(p, g, "mat.plain", json!({"color": "#ff0000"}));
            wire(p, g, r, o, "material");
            let hide = add(p, g, "3d.material", json!({"seen": false}));
            wire(p, g, o, hide, "scene");
            scene(p, g, &[wall, hide], json!({"samples": 64, "default_light": false, "clamp": 0}));
        });
        let pic = f.at(0.0);
        let want = Camera::default().pixel([200.0, -100.0, 900.0], [W as f64, H as f64]).unwrap();
        let (mut s, mut m) = (0.0, [0.0; 2]);
        for i in 0..W * H {
            let v = f.light(&pic, i % W, i / W)[0];
            s += v;
            m[0] += v * ((i % W) as f64 + 0.5);
            m[1] += v * ((i / W) as f64 + 0.5)
        }
        let r = 80.0 * 1483.64 / (1483.64 + 900.0) / 6.0;
        let area = std::f64::consts::PI * r * r;
        assert!((m[0] / s - want[0]).abs() < 0.3 && (m[1] / s - want[1]).abs() < 0.3 && (s / area - 1.0).abs() < 0.06, "{mat}: {:?} {want:?} {s} {area}", [m[0] / s, m[1] / s])
    }
    // surroundings in a mirror: the part of the picture that lies where it looks
    let f = film(W, H, |p, g, l| {
        let wall = add(p, g, "3d.shape", json!({"shape": "plane", "size": [6000, 6000, 1]}));
        let m = add(p, g, "mat.pbr", json!({"color": "#ffffff", "metal": 100, "rough": 0}));
        wire(p, g, m, wall, "material");
        let s = add(p, g, "3d.sky", json!({}));
        wire(p, g, l, s, "image");
        scene(p, g, &[wall, s], json!({"samples": 16}));
    });
    let pic = f.at(0.0);
    // seen are the four sides of behind: above left in the mirror is above and left of behind, which is the right edge of the picture's left... half turned: x
    let up = pic.at(150, 60);
    let down = pic.at(150, 120);
    assert!(up[2] < 0.2 && down[2] > 0.9 || up[0] > 0.9 && down[2] > 0.5, "{up:?} {down:?}")
}
/// Every picture of a material says at each place what the number would say for all of it.
#[test]
fn pictures_of_materials_are_their_numbers() {
    // white on the left, black on the right
    let shot = |mat: &str, v: Value, port: Option<&str>| {
        let f = film(W, H, |p, g, _| {
            let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [1920, 1080, 1]}));
            let m = add(p, g, mat, v);
            if let Some(port) = port {
                let k = add(p, g, "mask.rect", json!({"center": [0.25, 0.5], "size": [0.25, 0.5]}));
                let k = if port == "glow" {
                    let (black, white) = (add(p, g, "color", json!({"color": "#000000"})), add(p, g, "color", json!({"color": "#ffffff"})));
                    let both = add(p, g, "merge", json!({}));
                    connect_comp_nodes(p, g, black, both, 0).unwrap();
                    connect_comp_nodes(p, g, white, both, 1).unwrap();
                    wire(p, g, k, both, "mask");
                    both
                } else {
                    k
                };
                wire(p, g, k, m, port)
            }
            wire(p, g, m, o, "material");
            let l = add(p, g, "3d.light", json!({"type": "sun", "position": [0, -300, -1000]}));
            let s = add(p, g, "3d.sky", json!({"intensity": 0.3}));
            scene(p, g, &[o, l, s], json!({"samples": 32}));
        });
        f.at(0.0)
    };
    for (mat, port, v, hi, lo) in [
        ("mat.pbr", "rough", json!({"color": "#e02020", "metal": 100}), json!({"rough": 100}), json!({"rough": 0})),
        ("mat.pbr", "metal", json!({"color": "#e02020", "rough": 40}), json!({"metal": 100}), json!({"metal": 0})),
        ("mat.pbr", "opacity", json!({}), json!({"opacity": 100}), json!({"opacity": 0})),
        ("mat.pbr", "glow", json!({"color": "#000000", "glow": "#4080ff", "glow_gain": 1}), json!({}), json!({"glow_gain": 0})),
        ("mat.blinn", "shine", json!({"exponent": 3, "amount": 80}), json!({}), json!({"amount": 0})),
        ("mat.phong", "opacity", json!({}), json!({"opacity": 100}), json!({"opacity": 0})),
    ] {
        let with = |x: &Value| {
            let mut v = v.clone();
            x.as_object().unwrap().iter().for_each(|(k, y)| v[k] = y.clone());
            v
        };
        let (pic, hi, lo) = (shot(mat, v.clone(), Some(port)), shot(mat, with(&hi), None), shot(mat, with(&lo), None));
        let far = |a: &Pic, b: &Pic, from: usize, to: usize| (from..to).flat_map(|x| [40, 90, 140].map(|y| (x, y))).map(|(x, y)| (0..4).map(|k| (a.at(x, y)[k] - b.at(x, y)[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
        assert!(far(&hi, &lo, 10, 150) > 0.02, "{mat} {port}: the number does something");
        assert!(far(&pic, &hi, 10, 150) < 0.01 && far(&pic, &lo, 170, 310) < 0.01, "{mat} {port}: {} {}", far(&pic, &hi, 10, 150), far(&pic, &lo, 170, 310))
    }
}
/// A catcher that mirrors has what stands on it in it; points are balls as large as they say; bands of a picture are one picture.
#[test]
fn catchers_mirror_points_are_balls_and_bands_are_one_picture() {
    let f = film(W, H, |p, g, _| {
        let wall = add(p, g, "3d.shape", json!({"shape": "plane", "size": [6000, 6000, 1], "position": [0, 0, 400]}));
        let m = add(p, g, "mat.catcher", json!({"reflect": 50}));
        wire(p, g, m, wall, "material");
        let o = add(p, g, "3d.shape", json!({"shape": "sphere", "size": [300, 300, 300], "position": [200, -100, -100], "color": "#000000"}));
        let r = add(p, g, "mat.plain", json!({"color": "#ff0000"}));
        wire(p, g, r, o, "material");
        let hide = add(p, g, "3d.material", json!({"seen": false, "casts": false}));
        wire(p, g, o, hide, "scene");
        let k = add(p, g, "color", json!({"color": "#000000"}));
        let r = scene(p, g, &[wall, hide], json!({}));
        wire(p, g, k, r, "below");
    });
    let pic = f.at(0.0);
    let at = Camera::default().pixel([200.0, -100.0, 900.0], [W as f64, H as f64]).unwrap();
    let red = f.light(&pic, at[0] as usize, at[1] as usize)[0];
    assert!((red - 0.5).abs() < 0.02 && f.light(&pic, 40, 150)[0] < 0.01, "{red}");
    // a ball of 300 px of a 1080-line frame, seen from far: its rim is where the ray touches it
    let f = film(W, H, |p, g, _| {
        let text = pn_model::comp_space::points_text(&[-200.0f32, 60.0, 0.0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
        let o = add(p, g, "3d.points", json!({"points": text, "dots": 300, "color": "#00ff00"}));
        scene(p, g, &[o], json!({"samples": 1024}));
    });
    let pic = f.at(0.0);
    let (m, a) = middle(&pic);
    let d = math::home(40.0);
    // (the outline of a ball off the axis is an ellipse, longer away from the middle)
    let q = (200.0f64.powi(2) + 60.0f64.powi(2) + d * d).sqrt();
    let s = (150.0 / q).asin();
    let t = (200.0f64.hypot(60.0) / d).atan();
    let long = d * ((t + s).tan() - (t - s).tan()) * 0.5 / 6.0;
    let mid = d * ((t + s).tan() + (t - s).tan()) * 0.5;
    let wide = long * (1.0 - (t.sin() / s.cos()).powi(2)).sqrt();
    let k = mid / 200.0f64.hypot(60.0);
    let want = [160.0 - 200.0 * k / 6.0, 90.0 + 60.0 * k / 6.0];
    assert!((m[0] - want[0]).abs() < 0.05 && (m[1] - want[1]).abs() < 0.05 && (a / (std::f64::consts::PI * long * wide) - 1.0).abs() < 0.004, "{m:?} {want:?} {a} {}", std::f64::consts::PI * long * wide);
    // (it is drawn in several bands: 1024 samples of 320 px in a row)
    let g = film(W, H, |p, g, _| {
        let o = add(p, g, "3d.shape", json!({"shape": "sphere", "size": [300, 300, 300], "position": [-200, 60, 0], "segments": 256}));
        scene(p, g, &[o], json!({"samples": 4096}));
    });
    let (n, b) = middle(&g.at(0.0));
    assert!((n[0] - want[0]).abs() < 0.05 && (n[1] - want[1]).abs() < 0.05 && (b / a - 1.0).abs() < 0.004, "{n:?} {want:?} {b} {a}")
}
/// Bumps are the slope of their height; a map of normals is its normals.
#[test]
fn bumps_and_normals_turn_the_light() {
    // a ramp of height over the width: 300 px of 1080 lines up over 1920 to the right
    let sun = [0.6f64, 0.0, -0.8];
    let lit = |port: &str, v: Value, graph: &dyn Fn(&mut Project, Id) -> Id| {
        let f = film(W, H, |p, g, _| {
            let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [1920, 1080, 1]}));
            let m = add(p, g, "mat.pbr", v.clone());
            let c = graph(p, g);
            wire(p, g, c, m, port);
            wire(p, g, m, o, "material");
            let l = add(p, g, "3d.light", json!({"type": "sun", "position": sun.map(|x| x * 1000.0), "intensity": 0.8}));
            scene(p, g, &[o, l], json!({"samples": 16, "shadows": false}));
        });
        f.light(&f.at(0.0), 160, 90)[1] / 0.8
    };
    let base = json!({"color": "#ffffff", "ior": 1, "rough": 100, "bump": 300});
    // (a ramp of masks goes from 1 to 0, half as steep again in its middle)
    let ramp = |p: &mut Project, g: Id| add(p, g, "mask.gradient", json!({"from": [1, 0.5], "to": [0, 0.5]}));
    let got = lit("bump", base.clone(), &ramp);
    // the surface rises towards the eye along x by 450 of 1920 in the middle: its normal is (-450/1920, 0, -1)
    let n = math::unit([-450.0 / 1920.0, 0.0, -1.0]);
    let want = math::dot(n, sun);
    assert!((got - want).abs() < 6e-3, "{got} {want}");
    let mut other = base.clone();
    other["bump"] = json!(-300);
    let got = lit("bump", other, &ramp);
    let want = math::dot(math::unit([450.0 / 1920.0, 0.0, -1.0]), sun);
    assert!((got - want).abs() < 6e-3, "{got} {want}");
    // a normal that leans to the right: red more than a half
    let c = |p: &mut Project, g: Id| {
        // (a colour is what it looks like: its light is the number)
        let k = |x: f64| pn_color::Transfer::Srgb.encode(x);
        add(p, g, "color", json!({"color": [k(0.8), k(0.5), k(0.9), 1]}))
    };
    let got = lit("normal", json!({"color": "#ffffff", "ior": 1, "rough": 100}), &c);
    let n = math::unit([0.6, 0.0, -0.8]);
    let want = math::dot(n, sun);
    assert!((got - want).abs() < 0.03, "{got} {want}");
    // as strong as it is said
    for (k, n) in [(0.0, [0.0, 0.0, -1.0]), (2.0, math::unit([1.2, 0.0, -0.8]))] {
        let got = lit("normal", json!({"color": "#ffffff", "ior": 1, "rough": 100, "normals": k}), &c);
        assert!((got - math::dot(n, sun)).abs() < 0.03, "{k}: {got} {}", math::dot(n, sun))
    }
}
/// What else a picture of a scene can be: how far, which way, where, what.
#[test]
fn other_pictures_of_a_scene_are_its_numbers() {
    let shot = |v: Value| {
        film(W, H, |p, g, _| {
            let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [1500, 900, 1], "position": [0, 0, 200], "turn": [0, -40, 0]}));
            scene(p, g, &[o], v);
        })
    };
    let f = shot(json!({"pass": "depth", "from": 1000, "to": 3000, "samples": 1}));
    let pic = f.at(0.0);
    for x in [120, 160, 200] {
        // where the ray of the pixel meets the plane
        let dx = (x as f64 + 0.5 - 160.0) / 180.0 * 2.0 * 20f64.to_radians().tan();
        let (s, c) = 40f64.to_radians().sin_cos();
        // points of it are (u c, w, 200 - u s)
        let z = { // dx * z = u c, z - 1483.64 = 200 - u s
            let u = dx * 1683.638 / (c + dx * s);
            1683.638 - u * s
        };
        let want = 1.0 - (z - 1000.0) / 2000.0;
        let got = f.light(&pic, x, 90)[0];
        assert!((got - want).abs() < 3e-3, "{x}: {got} {want}")
    }
    let f = shot(json!({"pass": "normal", "samples": 1}));
    let n = f.light(&f.at(0.0), 160, 90);
    let (s, c) = 40f64.to_radians().sin_cos();
    assert!((n[0] - (0.5 - s * 0.5)).abs() < 4e-3 && (n[1] - 0.5).abs() < 4e-3 && (n[2] - (0.5 - c * 0.5)).abs() < 4e-3, "{n:?}");
    // as the camera has it: what faces it faces it from wherever it looks
    let aside = film(W, H, |p, g, _| {
        let o = add(p, g, "3d.shape", json!({"shape": "sphere", "segments": 256}));
        let c = add(p, g, "3d.camera", json!({"position": [1500, 300, 200], "aim": true}));
        scene(p, g, &[o, c], json!({"pass": "normal", "samples": 16}));
    });
    let n = aside.light(&aside.at(0.0), 160, 90);
    assert!((n[0] - 0.5).abs() < 0.02 && (n[1] - 0.5).abs() < 0.02 && n[2] < 0.01, "{n:?}");
    // places: the plane's own in space; things: each its own colour
    let f = film(W, H, |p, g, _| {
        let a = add(p, g, "3d.shape", json!({"shape": "plane", "size": [600, 900, 1], "position": [-400, 0, 0]}));
        let b = add(p, g, "3d.shape", json!({"shape": "plane", "size": [600, 900, 1], "position": [400, 0, 0]}));
        scene(p, g, &[a, b], json!({"pass": "object", "samples": 1}));
    });
    let pic = f.at(0.0);
    assert!((0..3).any(|k| (pic.at(90, 90)[k] - pic.at(230, 90)[k]).abs() > 0.05) && pic.at(90, 90) == pic.at(60, 120), "{:?} {:?}", pic.at(90, 90), pic.at(230, 90));
    let f = film(W, H, |p, g, _| {
        let a = add(p, g, "3d.shape", json!({"shape": "plane", "size": [2, 2, 1], "position": [0.2, 0.7, 0.4], "scale": [500, 500, 1]}));
        scene(p, g, &[a], json!({"pass": "position", "samples": 1}));
    });
    let n = f.light(&f.at(0.0), 160, 90);
    assert!((n[2] - 0.4).abs() < 5e-3, "{n:?}");
    let f = shot(json!({"pass": "uv", "samples": 1}));
    let n = f.light(&f.at(0.0), 160, 90);
    assert!((n[0] - 0.5).abs() < 5e-3 && (n[1] - 0.5).abs() < 5e-3 && n[2] < 1e-3, "{n:?}")
}
/// Merges place all that is in them; nodes that are off hand on; what is given a material has it, by name; lights of none are helped, and only when it is wanted.
#[test]
fn scenes_are_put_together() {
    let f = film(W, H, |p, g, _| {
        let o = add(p, g, "3d.shape", json!({"shape": "sphere", "size": [120, 120, 120], "position": [100, 0, 0]}));
        let m = add(p, g, "3d.merge", json!({"position": [-300, 60, 0], "turn": [0, 0, 90], "scale": [2, 2, 2]}));
        connect_comp_nodes(p, g, o, m, 0).unwrap();
        scene(p, g, &[m], json!({}));
    });
    // (100, 0) twice as far and turned to below: (0, 200), then moved
    let (m, a) = middle(&f.at(0.0));
    assert!((m[0] - 110.0).abs() < 0.5 && (m[1] - 133.4).abs() < 0.5 && (a / (std::f64::consts::PI * 400.0) - 1.0).abs() < 0.05, "{m:?} {a}");
    // about a pivot
    let f = film(W, H, |p, g, _| {
        let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [200, 100, 1], "pivot": [100, 0, 0], "turn": [0, 0, 180]}));
        scene(p, g, &[o], json!({}));
    });
    assert!((middle(&f.at(0.0)).0[0] - 160.0 - 200.0 / 6.0).abs() < 0.1, "{:?}", middle(&f.at(0.0)));
    let give = |only: &str, on: bool| {
        film(W, H, |p, g, _| {
            let a = add(p, g, "3d.shape", json!({"position": [-400, 0, 0]}));
            let b = add(p, g, "3d.shape", json!({"position": [400, 0, 0]}));
            mutate_comp(p, g, |_, c| {
                c.find_mut(a).unwrap().label = "Left".into();
                c.find_mut(b).unwrap().label = "Right".into();
                Ok(())
            })
            .unwrap();
            let m = add(p, g, "3d.merge", json!({}));
            connect_comp_nodes(p, g, a, m, 0).unwrap();
            connect_comp_nodes(p, g, b, m, 1).unwrap();
            let x = add(p, g, "3d.material", json!({"only": only}));
            wire(p, g, m, x, "scene");
            let r = add(p, g, "mat.plain", json!({"color": "#ff0000"}));
            wire(p, g, r, x, "material");
            mutate_comp(p, g, |_, c| {
                c.find_mut(x).unwrap().enabled = on;
                Ok(())
            })
            .unwrap();
            scene(p, g, &[x], json!({}));
        })
        .at(0.0)
    };
    let red = |p: &Pic, x: usize| p.at(x, 90)[0] > 0.95 && p.at(x, 90)[1] < 0.05;
    let (all, left, off) = (give("", true), give("left", true), give("", false));
    assert!(red(&all, 93) && red(&all, 227) && red(&left, 93) && !red(&left, 227) && !red(&off, 93));
    // without a light of its own a scene is lit, unless it is not to be
    let lit = |v: Value| film(W, H, |p, g, _| {
        let o = add(p, g, "3d.shape", json!({}));
        scene(p, g, &[o], v);
    }).at(0.0).at(160, 90)[1];
    assert!(lit(json!({})) > 0.3 && lit(json!({"default_light": false})) < 1e-3);
    // a mask, something below, an opacity
    let f = film(W, H, |p, g, l| {
        let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [4000, 4000, 1]}));
        let m = add(p, g, "mat.plain", json!({"color": "#000000"}));
        wire(p, g, m, o, "material");
        let r = scene(p, g, &[o], json!({"opacity": 50}));
        wire(p, g, l, r, "below");
        let k = add(p, g, "mask.rect", json!({"center": [0.25, 0.5], "size": [0.25, 0.5]}));
        wire(p, g, k, r, "mask");
    });
    let pic = f.at(0.0);
    assert!(pic.at(40, 40)[0] < 0.8 && pic.at(40, 40)[0] > 0.4 && pic.at(250, 40)[1] > 0.97, "{:?}", pic.at(40, 40))
}
/// The same picture whenever it is made, and at any size the same thing.
#[test]
fn a_scene_is_the_same_every_time() {
    let graph = |seed: i32| {
        move |p: &mut Project, g: Id, l: Id| {
            let a = add(p, g, "3d.shape", json!({"shape": "torus", "turn": [60, 20, 0], "size": [500, 200, 500]}));
            let m = add(p, g, "mat.pbr", json!({"metal": 60, "rough": 35, "color": "#e0a050"}));
            wire(p, g, m, a, "material");
            let b = add(p, g, "3d.image", json!({"position": [0, 0, 500], "lit": true, "width": 2400}));
            wire(p, g, l, b, "image");
            let c = add(p, g, "3d.camera", json!({"lens": 30}));
            let k = add(p, g, "3d.light", json!({"type": "spot", "size": 100}));
            let s = add(p, g, "3d.sky", json!({"intensity": 0.3}));
            keys(p, g, a, "turn", &[(0.0, [0.0; 4]), (2.0, [300.0, 200.0, 0.0, 0.0])]);
            scene(p, g, &[a, b, c, k, s], json!({"samples": 16, "shutter": 0.5, "seed": seed}));
        }
    };
    let f = film(W, H, graph(1));
    let a = f.at(1.0);
    pn_render::comp::purge();
    let b = film(W, H, graph(1)).at(1.0);
    assert!(a.px == b.px);
    f.at(0.5);
    assert!(f.at(1.0).px == a.px);
    let other = film(W, H, graph(2)).at(1.0);
    assert!(a.px != other.px && psnr(&a, &other) > 24.0, "{}", psnr(&a, &other));
    let name = |f: &Film, t: f64| f.plan(t).identity().unwrap().key;
    assert!(name(&f, 1.0) == name(&film(W, H, graph(1)), 1.0) && name(&f, 1.0) != name(&film(W, H, graph(2)), 1.0) && name(&f, 1.0) != name(&f, 0.5));
    let big = film(W * 2, H * 2, graph(1)).at(1.0);
    let half = Pic::from_fn(W, H, |_, _, i, j| {
        let at = |x: i32, y: i32| big.at((i * 2 + x) as usize, (j * 2 + y) as usize);
        std::array::from_fn(|k| (at(0, 0)[k] + at(1, 0)[k] + at(0, 1)[k] + at(1, 1)[k]) / 4.0)
    });
    assert!(psnr(&a, &half) > 25.0, "{}", psnr(&a, &half))
}
/// Too much is left out, and said.
#[test]
fn too_much_is_said() {
    let f = film(W, H, |p, g, _| {
        let mut all = vec![];
        for i in 0..3 {
            let m = add(p, g, "3d.merge", json!({}));
            for k in 0..8 {
                let l = add(p, g, "3d.light", json!({"type": "point", "position": [i * 100, k * 50, -500]}));
                connect_comp_nodes(p, g, l, m, k).unwrap()
            }
            all.push(m)
        }
        all.push(add(p, g, "3d.shape", json!({})));
        scene(p, g, &all, json!({}));
    });
    let w = f.told(0.0).1;
    assert!(w.iter().any(|w| w.contains("24 lights") && w.contains("16")), "{w:?}");
    let f = film(1920, 1080, |p, g, _| {
        let o = add(p, g, "3d.shape", json!({"size": [4000, 4000, 100]}));
        let l: Vec<Id> = (0..4).map(|i| add(p, g, "3d.light", json!({"position": [i * 300, -500, -900]}))).collect();
        scene(p, g, &[vec![o], l].concat(), json!({"samples": 1024}));
    });
    let (pic, w) = f.told(0.0);
    assert!(w.iter().any(|w| w.contains("1024 samples")), "{w:?}");
    assert!(pic.at(900, 500)[3] > 0.99);
    // sixteen of twenty-four lights give sixteen times the light of one
    let f = film(W, H, |p, g, _| {
        let (r, o) = (add(p, g, "3d.merge", json!({})), add(p, g, "3d.shape", json!({"shape": "plane", "size": [4000, 4000, 1]})));
        let m = add(p, g, "mat.pbr", json!({"color": "#ffffff", "ior": 1, "rough": 100}));
        wire(p, g, m, o, "material");
        let mut all = vec![r, o];
        for _ in 0..3 {
            let m = add(p, g, "3d.merge", json!({}));
            for k in 0..8 {
                let l = add(p, g, "3d.light", json!({"type": "ambient", "intensity": 0.05}));
                connect_comp_nodes(p, g, l, m, k).unwrap()
            }
            all.push(m)
        }
        scene(p, g, &all, json!({}));
    });
    let (pic, _) = f.told(0.0);
    assert!((f.light(&pic, 160, 90)[0] - 0.8).abs() < 0.01, "{:?}", f.light(&pic, 160, 90));
    // pictures on surfaces: those that are too many are not looked for anywhere
    let f = film(W, H, |p, g, _| {
        let mut merges = vec![];
        for i in 0..5 {
            let m = add(p, g, "3d.merge", json!({}));
            for k in 0..8 {
                let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [200, 200, 1], "position": [k as f64 * 220.0 - 770.0, i as f64 * 210.0 - 420.0, 0]}));
                let c = add(p, g, "color", json!({"color": [0.2, 0.02 * (i * 8 + k) as f64, 0.1, 1]}));
                let x = add(p, g, "mat.plain", json!({}));
                wire(p, g, c, x, "color");
                wire(p, g, x, o, "material");
                connect_comp_nodes(p, g, o, m, k).unwrap()
            }
            merges.push(m)
        }
        scene(p, g, &merges, json!({"samples": 4}));
    });
    let (pic, w) = f.told(0.0);
    assert!(w.iter().any(|w| w.contains("40 pictures") && w.contains("32")), "{w:?}");
    let at = |i: usize, k: usize| pic.at((160.0 + (k as f64 * 220.0 - 770.0) / 6.0) as usize, (90.0 + (i as f64 * 210.0 - 420.0) / 6.0) as usize);
    for (i, k) in [(0, 0), (2, 5), (3, 7)] {
        assert!((at(i, k)[1] - 0.02 * (i * 8 + k) as f32).abs() < 0.06 && (at(i, k)[0] - 0.2).abs() < 0.06, "{i} {k}: {:?}", at(i, k))
    }
    for (i, k) in [(4, 0), (4, 7)] {
        assert!(at(i, k)[0] > 0.95 && at(i, k)[2] > 0.95, "{i} {k}: {:?}", at(i, k))
    }
    // triangles: what does not fit is left out, what does is drawn
    let f = film(W, H, |p, g, _| {
        let all: Vec<Id> = (0..8).map(|i| add(p, g, "3d.shape", json!({"shape": "sphere", "segments": 512, "size": [150 + i, 150, 150], "position": [i as f64 * 220.0 - 770.0, 0, 0]}))).collect();
        scene(p, g, &all, json!({"samples": 4}));
    });
    let (pic, w) = f.told(0.0);
    assert!(w.iter().any(|w| w.contains("2000000 triangles")), "{w:?}");
    let x = |i: usize| pic.at((160.0 + (i as f64 * 220.0 - 770.0) / 6.0) as usize, 90)[3];
    assert!(x(0) > 0.99 && x(6) > 0.99 && x(7) < 0.01, "{} {} {}", x(0), x(6), x(7))
}
const FILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../three/tests/files");
fn shown(name: &str, v: Value, more: &[(&str, Value)], r: Value) -> Pic {
    let f = film(W * 2, H * 2, |p, g, _| {
        let mut v = v;
        v["path"] = json!(format!("{FILES}/{name}"));
        let o = add(p, g, "3d.model", v);
        let mut all = vec![o];
        for (k, v) in more {
            all.push(add(p, g, k, v.clone()))
        }
        scene(p, g, &all, r);
    });
    f.at(0.0)
}
/// Files of others in the window of a scene (a look: `POUNCE_SHEETS=1 POUNCE_3D=folder`).
#[test]
#[ignore]
fn a_look_at_files() {
    let Ok(dir) = std::env::var("POUNCE_3D") else { return };
    let mut list: Vec<_> = std::fs::read_dir(dir).unwrap().filter_map(|e| Some(e.ok()?.path())).filter(|p| pn_three::read::reads(p)).collect();
    list.sort();
    let mut sheet = Sheet::new(4, W * 2, H * 2);
    for path in list {
        let f = film(W * 2, H * 2, |p, g, _| {
            let o = add(p, g, "3d.model", json!({"path": path.to_str().unwrap(), "turn": [15, -30, 0], "fit": 800}));
            let s = add(p, g, "3d.sky", json!({"intensity": 0.7, "seen": false}));
            let l = add(p, g, "3d.light", json!({"size": 120}));
            scene(p, g, &[o, s, l], json!({}));
        });
        let t = std::time::Instant::now();
        let (pic, w) = f.told(1.0);
        println!("{}: {:.0} ms {w:?}", path.display(), t.elapsed().as_secs_f64() * 1e3);
        sheet.add(path.file_name().unwrap().to_str().unwrap(), &over_gray(&pic))
    }
    println!("{}", sheet.save("three_files").display());
}
fn over_gray(p: &Pic) -> Pic {
    Pic { px: p.px.iter().map(|c| { let k = 0.35 * (1.0 - c[3]); [(c[0] + k).clamp(0.0, 1.0), (c[1] + k).clamp(0.0, 1.0), (c[2] + k).clamp(0.0, 1.0), 1.0] }).collect(), ..p.clone() }
}
fn title(v: Value) -> (Project, Id, Id) {
    let (p, s) = Setup::space(W as u32 * 2, H as u32 * 2, "rec709").build();
    let mut p = Project::clone(&p);
    let sid = s.id;
    let id = s.video[0].clips[0].id;
    let mut g = ParamSet::default();
    for (k, x) in v.as_object().into_iter().flatten() {
        g.set_json(schemas::title(), k, x, None).unwrap_or_else(|e| panic!("{k}: {e}"))
    }
    let q = Arc::make_mut(p.sequences.get_mut(&sid).unwrap());
    let tr = Arc::make_mut(&mut q.video[0]);
    let c = Arc::make_mut(&mut tr.clips[0]);
    *c = Clip { id, kind: ClipKind::Title, gen_params: g, dur: Time::SECOND * 5, ..Default::default() };
    (p, sid, id)
}
fn title_at(v: Value, t: f64) -> Pic {
    let (p, sid, _) = title(v);
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    let plan = Plan::build(&p, &s, s.rate.snap_down(Time::from_secs(t)), &RenderOpts { transparent: true, ..opts(s.width, s.height) });
    let (pic, i) = render_info(&plan, &move |_: &Need| None);
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
    pic
}
#[test]
#[ignore]
fn a_look_at_titles() {
    let mut sheet = Sheet::new(3, W * 2, H * 2);
    let base = json!({"text": "Pounce 三维", "size": 150, "weight": 900, "d3": true});
    for (name, v) in [
        ("flat", json!({"d3": false})),
        ("front", json!({})),
        ("turned", json!({"d3_turn": [10, 35, 0], "d3_depth": 120})),
        ("gold", json!({"color": "#e8b84a", "d3_side": "#b07f2a", "d3_bevel_color": "#ffe9b0", "d3_metal": [100, 100, 100, 100], "d3_rough": [25, 30, 15, 40], "d3_turn": [-10, -30, 0], "d3_bevel": 8})),
        ("hollow", json!({"d3_edge": "hollow", "d3_bevel": 10, "d3_turn": [0, 40, 0]})),
        ("step", json!({"d3_edge": "step", "d3_bevel": 10, "d3_turn": [0, -40, 0], "d3_both": true})),
        ("blurred", json!({"d3_turn": [0, 60, 0], "d3_lens": 120})),
        ("wall", json!({"d3_wall_away": 200, "d3_light": [-60, 50], "d3_light_size": 20})),
        ("word anim", json!({"anim_in": 25, "anim_in_dur": 4})),
    ] {
        let mut b = base.clone();
        v.as_object().unwrap().iter().for_each(|(k, x)| b[k] = x.clone());
        sheet.add(name, &over_gray(&title_at(b, 1.0)))
    }
    println!("{}", sheet.save("three_titles").display());
}
fn stored(list: Vec<(&str, Pic)>, sheet_name: &str) {
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    let mut sheet = Sheet::new(3, W * 2, H * 2);
    let mut wrong = vec![];
    for (name, pic) in &list {
        let pic = over_gray(pic);
        let file = Path::new(DIR).join(format!("three-{name}.png"));
        if bless {
            std::fs::write(&file, png(pic.w, pic.h, &pic.px.iter().map(|c| [0, 1, 2].map(|k| (c[k] * 255.0).round() as u8)).collect::<Vec<_>>())).unwrap();
        }
        let want = Pic::from_image(&pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display())));
        // (a sample of an edge may fall on its other side on another graphics processor)
        let off = pic.px.iter().zip(&want.px).filter(|(a, b)| (0..3).any(|k| (a[k] - b[k]).abs() > 2.0 / 255.0)).count();
        if (want.w, want.h) != (pic.w, pic.h) || off * 1000 > pic.px.len() {
            wrong.push(format!("{name}: {off} of {} off", pic.px.len()))
        }
        if pic.w == W * 2 {
            sheet.add(*name, &pic)
        }
    }
    if std::env::var_os("POUNCE_SHEETS").is_some() {
        println!("{}", sheet.save(sheet_name).display());
    }
    assert!(wrong.is_empty(), "{wrong:?}")
}
/// Stored pictures of scenes: solids with shadows and depth of field, materials on balls, a picture on a plane in perspective, surroundings, projections.
#[test]
fn scenes_are_the_stored_pictures() {
    let (w, h) = (W * 2, H * 2);
    let solids = film(w, h, |p, g, _| {
        let floor = add(p, g, "3d.shape", json!({"shape": "plane", "size": [6000, 6000, 1], "turn": [90, 0, 0], "position": [0, 300, 0], "color": "#8890a0"}));
        let mut all = vec![floor];
        let colors = ["#d05040", "#40a060", "#4060d0", "#d0b040", "#a050c0", "#40b0b0"];
        for (i, s) in ["cube", "sphere", "cylinder", "cone", "torus", "capsule"].iter().enumerate() {
            let x = (i % 3) as f64 * 480.0 - 480.0;
            let z = (i / 3) as f64 * 600.0 - 200.0;
            let o = add(p, g, "3d.shape", json!({"shape": s, "size": [260, 260, 260], "position": [x, 160, z], "turn": [20, i * 30, 0], "color": colors[i]}));
            all.push(o)
        }
        all.push(add(p, g, "3d.camera", json!({"position": [300, -500, -1500], "aim": true, "target": [0, 140, 100], "lens": 25, "at_target": true})));
        all.push(add(p, g, "3d.light", json!({"type": "spot", "position": [-700, -1100, -800], "size": 160, "cone": 70, "intensity": 0.9})));
        all.push(add(p, g, "3d.light", json!({"type": "ambient", "intensity": 0.15, "color": "#a0b8ff"})));
        scene(p, g, &all, json!({}));
    });
    let balls = film(w, h, |p, g, _| {
        let mut all = vec![];
        for (i, (k, v)) in [
            ("mat.pbr", json!({"color": "#c08050", "rough": 20})),
            ("mat.pbr", json!({"color": "#ffc860", "rough": 25, "metal": 100})),
            ("mat.pbr", json!({"color": "#f0f0f0", "rough": 80})),
            ("mat.blinn", json!({"color": "#b03030", "amount": 40, "exponent": 80, "reflect": 20})),
            ("mat.phong", json!({"color": "#3050b0", "amount": 40, "exponent": 30})),
            ("mat.plain", json!({"color": "#40c080"})),
        ]
        .into_iter()
        .enumerate()
        {
            let o = add(p, g, "3d.shape", json!({"shape": "sphere", "size": [420, 420, 420], "segments": 128, "position": [(i % 3) as f64 * 500.0 - 500.0, (i / 3) as f64 * 480.0 - 240.0, 0]}));
            let m = add(p, g, k, v);
            wire(p, g, m, o, "material");
            all.push(o)
        }
        all.push(add(p, g, "3d.light", json!({"type": "sun", "position": [-500, -800, -900]})));
        let c = add(p, g, "gradient", json!({"color_a": "#204080", "color_b": "#f0e0c0", "from": [0.5, 0.0], "to": [0.5, 1.0]}));
        let s = add(p, g, "3d.sky", json!({"seen": true, "intensity": 0.8}));
        wire(p, g, c, s, "image");
        all.push(s);
        scene(p, g, &all, json!({}));
    });
    let plane = film(w, h, |p, g, l| {
        let i = add(p, g, "3d.image", json!({"turn": [50, 25, 0]}));
        wire(p, g, l, i, "image");
        let o = add(p, g, "3d.shape", json!({"shape": "cube", "size": [360, 360, 360], "turn": [20, 40, 0], "position": [300, -260, -200]}));
        let m = add(p, g, "mat.pbr", json!({"rough": 70}));
        wire(p, g, l, m, "color");
        let x = add(p, g, "mat.map", json!({"repeat": [2, 2], "rotation": 30, "wrap": "mirror"}));
        wire(p, g, m, x, "material");
        wire(p, g, x, o, "material");
        scene(p, g, &[i, o], json!({}));
    });
    let projected = film(w, h, |p, g, l| {
        let wall = add(p, g, "3d.shape", json!({"shape": "plane", "size": [3000, 2000, 1], "position": [0, 0, 500]}));
        let o = add(p, g, "3d.shape", json!({"shape": "cylinder", "size": [400, 700, 400], "position": [-100, 100, 0]}));
        let from = add(p, g, "3d.camera", json!({"position": [500, 0, -1300], "aim": true}));
        let m = add(p, g, "mat.project", json!({"lit": true}));
        wire(p, g, l, m, "image");
        wire(p, g, from, m, "camera");
        let grey = add(p, g, "mat.pbr", json!({"color": "#505050"}));
        wire(p, g, grey, m, "material");
        wire(p, g, m, wall, "material");
        wire(p, g, m, o, "material");
        let l = add(p, g, "3d.light", json!({"position": [-800, -600, -900], "size": 200}));
        scene(p, g, &[wall, o, l], json!({}));
    });
    let caught = film(w, h, |p, g, l| {
        let floor = add(p, g, "3d.shape", json!({"shape": "plane", "size": [4000, 4000, 1], "turn": [90, 0, 0], "position": [0, 250, 0]}));
        let m = add(p, g, "mat.catcher", json!({"density": 70, "reflect": 30}));
        wire(p, g, m, floor, "material");
        let o = add(p, g, "3d.shape", json!({"shape": "torus", "size": [400, 160, 400], "position": [0, 60, 0], "turn": [60, 20, 0], "color": "#e0a030"}));
        let c = add(p, g, "3d.camera", json!({"position": [0, -300, -1400], "aim": true}));
        let k = add(p, g, "3d.light", json!({"position": [-500, -900, -500], "size": 220}));
        let r = scene(p, g, &[floor, o, c, k], json!({}));
        wire(p, g, l, r, "below");
    });
    let moved = film(w, h, |p, g, _| {
        let o = add(p, g, "3d.shape", json!({"shape": "cube", "size": [300, 300, 300]}));
        keys(p, g, o, "turn", &[(0.0, [0.0; 4]), (1.0, [200.0, 400.0, 0.0, 0.0])]);
        let b = add(p, g, "3d.shape", json!({"shape": "sphere", "size": [200, 200, 200]}));
        keys(p, g, b, "position", &[(0.0, [-1800.0, 0.0, 200.0, 0.0]), (1.0, [1800.0, 0.0, 200.0, 0.0])]);
        scene(p, g, &[o, b], json!({"shutter": 0.6, "samples": 64}));
    });
    stored(vec![("solids", solids.at(0.0)), ("balls", balls.at(0.0)), ("plane", plane.at(0.0)), ("projected", projected.at(0.0)), ("caught", caught.at(0.0)), ("moved", moved.at(0.6))], "three_scenes")
}
/// GF: a title of bodies with a fixed camera and light, at two sizes of the frame; a letter by itself turns about its own middle.
#[test]
fn titles_of_bodies_are_the_stored_pictures() {
    let base = json!({"text": "Ab3", "font": "Menlo", "weight": 700, "size": 420, "d3": true, "d3_depth": 120, "d3_bevel": 10, "d3_turn": [-14, 24, 0], "color": "#e8e0d0", "d3_side": "#405080", "d3_bevel_color": "#ffd080", "d3_light": [-40, 45], "d3_fov": 45});
    let with = |v: Value| {
        let mut b = base.clone();
        v.as_object().unwrap().iter().for_each(|(k, x)| b[k] = x.clone());
        b
    };
    let small = title_at(base.clone(), 1.0);
    let large = {
        let (p, sid, _) = title(base.clone());
        let mut p = p;
        {
            let q = Arc::make_mut(p.sequences.get_mut(&sid).unwrap());
            (q.width, q.height) = (W as u32 * 4, H as u32 * 4)
        }
        let p = Arc::new(p);
        let s = p.seq(sid).unwrap().clone();
        let plan = Plan::build(&p, &s, s.rate.snap_down(Time::from_secs(1.0)), &RenderOpts { transparent: true, ..opts(s.width, s.height) });
        render_info(&plan, &move |_: &Need| None).0
    };
    assert_eq!(large.w, W * 4);
    // the same thing at another size
    let half = Pic::from_fn(W * 2, H * 2, |_, _, i, j| {
        let at = |x: i32, y: i32| large.at((i * 2 + x) as usize, (j * 2 + y) as usize);
        std::array::from_fn(|k| (at(0, 0)[k] + at(1, 0)[k] + at(0, 1)[k] + at(1, 1)[k]) / 4.0)
    });
    assert!(psnr(&small, &half) > 32.0, "{}", psnr(&small, &half));
    let each = title_at(with(json!({"d3_turn": [0, 0, 0], "unit_turn": [0, 60], "unit_away": 0.4})), 1.0);
    let edges = title_at(with(json!({"d3_edge": "step", "d3_both": true, "d3_turn": [10, 150, 0]})), 1.0);
    let metal = title_at(with(json!({"d3_metal": [100, 100, 100, 100], "d3_rough": [20, 40, 10, 50], "d3_mirror": 100})), 1.0);
    stored(vec![("title-small", small), ("title-large", large), ("title-each", each), ("title-edges", edges), ("title-metal", metal)], "three_titles_stored")
}
/// What every part of a title of bodies does: faces have their colours, depth, light, shadow, the wall, the lens, units that turn by themselves over time.
#[test]
fn a_title_of_bodies_is_what_it_says() {
    let base = json!({"text": "I", "font": "Menlo", "weight": 700, "size": 700, "d3": true, "d3_depth": 200, "d3_bevel": 0, "d3_wall": false, "d3_mirror": 0, "d3_ambient": 100, "d3_light_gain": 0, "d3_shadow": false, "color": "#ff0000", "d3_side": "#00ff00", "d3_bevel_color": "#0000ff", "d3_back": "#ffff00", "d3_rough": [100, 100, 100, 100]});
    let with = |v: Value| {
        let mut b = base.clone();
        v.as_object().unwrap().iter().for_each(|(k, x)| b[k] = x.clone());
        b
    };
    let count = |p: &Pic, c: [f32; 3]| p.px.iter().filter(|x| x[3] > 0.99 && (0..3).all(|k| (x[k] - c[k]).abs() < 0.25)).count();
    let (red, green, blue, yellow) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0, 0.0]);
    // from in front: as large as the flat letter, of its colour; what its thickness shows is its sides
    let front = title_at(base.clone(), 1.0);
    let flat = title_at(with(json!({"d3": false})), 1.0);
    let n = count(&flat, red);
    assert!((count(&front, red) as f64 / n as f64 - 1.0).abs() < 0.02, "{} {n}", count(&front, red));
    let side = title_at(with(json!({"d3_turn": [0, 60, 0]})), 1.0);
    assert!(count(&side, green) > 2000 && count(&side, red) > n / 4);
    let thick = title_at(with(json!({"d3_turn": [0, 60, 0], "d3_depth": 400})), 1.0);
    assert!(count(&thick, green) as f64 > count(&side, green) as f64 * 1.6);
    let back = title_at(with(json!({"d3_turn": [0, 180, 0]})), 1.0);
    assert!(count(&back, yellow) > n / 2 && count(&back, red) == 0);
    let bevel = title_at(with(json!({"d3_bevel": 25})), 1.0);
    assert!(count(&bevel, blue) > 500 && count(&bevel, red) < count(&front, red));
    // farther away is smaller; a wider eye nearer to its place sees the plane of the title as large
    let away = title_at(with(json!({"d3_away": math::home(40.0)})), 1.0);
    assert!((count(&away, red) as f64 / n as f64 - 0.25).abs() < 0.02, "{}", count(&away, red) as f64 / n as f64);
    assert!((count(&title_at(with(json!({"d3_fov": 80})), 1.0), red) as f64 / n as f64 - 1.0).abs() < 0.03);
    // light from the right brightens what faces right: sides in a light from everywhere are alike
    let lit = |a: f64| title_at(with(json!({"d3_turn": [0, 0, 0], "d3_ambient": 0, "d3_light_gain": 1, "d3_light": [a, 0]})), 1.0);
    let mean = |p: &Pic| p.px.iter().map(|c| c[0] as f64).sum::<f64>();
    let (a, b) = (mean(&lit(0.0)), mean(&lit(60.0)));
    assert!((b / a - 0.5f64.powf(1.0 / 2.4)).abs() < 0.05, "{} of it at 60 degrees", b / a);
    // the wall: a shadow beside the letter, as dark as it is said, none when it is off
    let wall = |v: Value| title_at(with(json!({"d3_shadow": true, "d3_wall": true, "d3_light_gain": 1, "d3_light": [-50, 30], "d3_wall_dark": 80}).as_object().unwrap().iter().chain(v.as_object().unwrap()).map(|(k, x)| (k.clone(), x.clone())).collect::<serde_json::Map<_, _>>().into()), 1.0);
    let dark = |p: &Pic| p.px.iter().filter(|c| c[3] > 0.6 && c[3] < 0.9 && c[0] < 0.05).count();
    assert!(dark(&wall(json!({}))) > 2000 && dark(&wall(json!({"d3_wall": false}))) < 100 && dark(&wall(json!({"d3_shadow": false}))) < 100);
    // the shadow of flat letters: beside and below them, as dark and as far as it says, under them; also together with the wall
    let cast = |v: Value| {
        let mut b = json!({"shadow": true, "shadow_offset": [40, 60], "shadow_blur": 0, "shadow_color": [0, 0, 0, 0.5]});
        v.as_object().unwrap().iter().for_each(|(k, x)| b[k] = x.clone());
        title_at(with(b), 1.0)
    };
    let (one, plain) = (cast(json!({})), &front);
    let half = |p: &Pic| p.px.iter().filter(|c| (c[3] - 0.5).abs() < 0.02 && c[0] < 0.02).count();
    assert!(half(&one) > 3000 && half(plain) == 0 && count(&one, red) == count(plain, red), "{} {}", half(&one), half(plain));
    // 40 and 60 points are 20 and 30 px here... as large a frame as 1080 lines is three times as large
    let moved = |p: &Pic| { let v: Vec<usize> = (0..p.px.len()).filter(|i| (p.px[*i][3] - 0.5).abs() < 0.02 && p.px[*i][0] < 0.02).collect(); (v.iter().map(|i| i % p.w).max().unwrap(), v.iter().map(|i| i / p.w).max().unwrap()) };
    let edge = |p: &Pic| { let v: Vec<usize> = (0..p.px.len()).filter(|i| p.px[*i][3] > 0.5).collect(); (v.iter().map(|i| i % p.w).max().unwrap(), v.iter().map(|i| i / p.w).max().unwrap()) };
    let (a, b) = (moved(&one), edge(plain));
    assert!((a.0 as f64 - b.0 as f64 - 40.0 / 3.0).abs() < 1.6 && (a.1 as f64 - b.1 as f64 - 20.0).abs() < 1.6, "{a:?} {b:?}");
    let strong = cast(json!({"shadow_strength": 200, "shadow_color": [0, 0, 0, 1]}));
    assert!(strong.px.iter().filter(|c| c[3] > 0.98 && c[0] < 0.02).count() > 3000);
    // as strong as it is said: a soft one reaches farther
    let much = |v: f64| cast(json!({"shadow_blur": 60, "shadow_color": [0, 0, 0, 1], "shadow_strength": v})).px.iter().filter(|c| c[3] > 0.9 && c[0] < 0.02).count();
    let (one_, four) = (much(100.0), much(400.0));
    assert!(four > one_ + 1500, "{one_} {four}");
    let both = cast(json!({"d3_wall": true, "d3_shadow": true, "d3_light_gain": 1, "d3_light": [-50, 30], "d3_wall_dark": 80}));
    let alone = title_at(with(json!({"d3_wall": true, "d3_shadow": true, "d3_light_gain": 1, "d3_light": [-50, 30], "d3_wall_dark": 80})), 1.0);
    let dark = |p: &Pic| p.px.iter().filter(|c| c[0] < 0.05).map(|c| c[3] as f64).sum::<f64>();
    assert!(dark(&both) > dark(&alone) + 300.0, "{} {}", dark(&both), dark(&alone));
    // out of focus
    let soft = title_at(with(json!({"d3_turn": [0, 70, 0], "d3_depth": 600, "d3_lens": 600, "d3_samples": 128})), 1.0);
    assert!(psnr(&soft, &title_at(with(json!({"d3_turn": [0, 70, 0], "d3_depth": 600})), 1.0)) < 30.0);
    // one after the other: keys of a unit run later for the second letter
    let (mut p, sid, id) = title(with(json!({"text": "II", "size": 400, "unit_delay": 1.0})));
    {
        let q = Arc::make_mut(p.sequences.get_mut(&sid).unwrap());
        let tr = Arc::make_mut(&mut q.video[0]);
        let c = Arc::make_mut(&mut tr.clips[0]);
        assert_eq!(c.id, id);
        let k = |t: f64, v: f32| Keyframe { interp: Interp::Hold, ..Keyframe::vec(Time::from_secs(t), [0.0, v, 0.0, 0.0]) };
        c.gen_params.set_keys(schemas::title(), "unit_turn", vec![k(0.0, 0.0), k(1.0, 90.0)]).unwrap()
    }
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    let at = |t: f64| {
        let plan = Plan::build(&p, &s, s.rate.snap_down(Time::from_secs(t)), &RenderOpts { transparent: true, ..opts(s.width, s.height) });
        render_info(&plan, &move |_: &Need| None).0
    };
    let halves = |p: &Pic| {
        let f = |from: usize, to: usize| (0..p.h).flat_map(|y| (from..to).map(move |x| (x, y))).filter(|(x, y)| { let c = p.at(*x, *y); c[3] > 0.99 && c[0] > 0.8 && c[1] < 0.2 }).count();
        [f(0, p.w / 2), f(p.w / 2, p.w)]
    };
    let (a, b, c) = (halves(&at(0.5)), halves(&at(1.5)), halves(&at(2.5)));
    assert!(a[0] > 500 && a[1] > 500 && b[0] < 50 && b[1] > 500 && c[0] < 50 && c[1] < 50, "{a:?} {b:?} {c:?}")
}
/// A text node of a composition with bodies is the title with bodies; letters in a scene take materials face by face and stand where they are put.
#[test]
fn letters_stand_in_scenes() {
    let v = json!({"text": "Ab", "font": "Menlo", "weight": 700, "size": 400, "d3": true, "d3_depth": 150, "d3_turn": [10, 40, 0], "d3_bevel": 12, "d3_wall": false});
    let same = film(W * 2, H * 2, |p, g, _| {
        let t = add(p, g, "text", v.clone());
        out(p, g, t)
    });
    assert!(psnr(&same.at(0.0), &title_at(v, 0.0)) > 45.0);
    let shot = |things: Value| {
        film(W * 2, H * 2, |p, g, _| {
            let t = add(p, g, "3d.text", json!({"text": "I", "font": "Menlo", "weight": 700, "size": 700, "d3_depth": 200, "d3_bevel": 25, "d3_turn": [0, 50, 0]}));
            for (port, c) in [("front", "#ff0000"), ("side", "#00ff00"), ("bevel", "#0000ff"), ("back", "#ffff00")] {
                let m = add(p, g, "mat.plain", json!({"color": c}));
                wire(p, g, m, t, port)
            }
            let m = add(p, g, "3d.merge", things);
            connect_comp_nodes(p, g, t, m, 0).unwrap();
            scene(p, g, &[m], json!({}));
        })
        .at(0.0)
    };
    let count = |p: &Pic, c: [f32; 3]| p.px.iter().filter(|x| x[3] > 0.99 && (0..3).all(|k| (x[k] - c[k]).abs() < 0.1)).count();
    let pic = shot(json!({}));
    assert!(count(&pic, [1.0, 0.0, 0.0]) > 1000 && count(&pic, [0.0, 1.0, 0.0]) > 1000 && count(&pic, [0.0, 0.0, 1.0]) > 300, "{:?}", [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|c| count(&pic, c)));
    let back = shot(json!({"turn": [0, 180, 0]}));
    assert!(count(&back, [1.0, 1.0, 0.0]) > 1000 && count(&back, [1.0, 0.0, 0.0]) == 0);
    let (m, a) = middle(&pic);
    let (n, b) = middle(&shot(json!({"position": [300, 0, 0]})));
    // (its middle is 100 behind the plane of the frame)
    let want = 100.0 * math::home(40.0) / (math::home(40.0) + 100.0);
    assert!((n[0] - m[0] - want).abs() < 2.0 && (n[1] - m[1]).abs() < 1.0 && (b / a - 1.0).abs() < 0.2, "{m:?} {n:?} {a} {b}")
}
/// GF: scenes of files: the same out of every form, with their materials, at two moments.
#[test]
fn files_are_the_stored_pictures() {
    let at = |name: &str, t: f64, v: Value| {
        let f = film(W * 2, H * 2, |p, g, _| {
            let mut v = v;
            v["path"] = json!(format!("{FILES}/{name}"));
            let o = add(p, g, "3d.model", v);
            let l = add(p, g, "3d.light", json!({"size": 80}));
            let a = add(p, g, "3d.light", json!({"type": "ambient", "intensity": 0.25}));
            // (the lens of that camera is as wide as the scene)
            scene(p, g, &[o, l, a], json!({"depth": false}));
        });
        f.at(t)
    };
    let usd = at("more.usda", 0.0, json!({"turn": [10, 30, 0], "fit": 800}));
    for e in ["usdc", "usdz"] {
        assert!(max_diff(&at(&format!("more.{e}"), 0.0, json!({"turn": [10, 30, 0], "fit": 800})), &usd) < 2.0 / 255.0, "{e}")
    }
    let later = at("more.usda", 1.0, json!({"turn": [10, 30, 0], "fit": 800}));
    assert!(psnr(&usd, &later) < 45.0, "its places move");
    let eye = at("more.usda", 0.0, json!({"fit": 0, "camera": true, "unit": 100}));
    let abc = at("box.abc", 0.0, json!({"turn": [20, 40, 0]}));
    let only = at("more.usda", 0.0, json!({"turn": [10, 30, 0], "fit": 800, "only": "ball"}));
    assert!(only.px.iter().filter(|c| c[3] > 0.5).count() < usd.px.iter().filter(|c| c[3] > 0.5).count());
    stored(vec![("file-usd", usd), ("file-later", later), ("file-eye", eye), ("file-abc", abc), ("file-only", only)], "three_files_stored")
}
/// Files of the other forms, made here: OBJ with materials and a picture beside it, glTF with a bone that bends what hangs on it, FBX, points of PLY.
#[test]
fn files_of_other_forms_are_the_stored_pictures() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/three-forms");
    std::fs::create_dir_all(&dir).unwrap();
    let put = |name: &str, b: &[u8]| std::fs::write(dir.join(name), b).unwrap();
    // a house: walls with bricks, a roof of metal
    put("bricks.png", &png(64, 64, &(0..4096).map(|i| { let (x, y) = (i % 64, i / 64); let row = y / 16; if y % 16 == 0 || (x + row % 2 * 16) % 32 == 0 { [220, 215, 205] } else { [150, 60, 40] } }).collect::<Vec<_>>()));
    put("house.mtl", b"newmtl wall\nKd 1 1 1\nPr 0.9\nmap_Kd bricks.png\nnewmtl roof\nKd 0.2 0.4 0.7\nPr 0.3\nPm 1\n");
    put("house.obj", b"mtllib house.mtl\nv -1 0 -1\nv 1 0 -1\nv 1 0 1\nv -1 0 1\nv -1 1 -1\nv 1 1 -1\nv 1 1 1\nv -1 1 1\nv -1 2 0\nv 1 2 0\nvt 0 0\nvt 2 0\nvt 2 1\nvt 0 1\nvt 1 2\no house\nusemtl wall\nf 4/1 3/2 7/3 8/4\nf 2/1 1/2 5/3 6/4\nf 3/1 2/2 6/3 7/4\nf 1/1 4/2 8/3 5/4\nf -4/4 -5/3 -1/5\nf 8/4 5/3 9/5\nusemtl roof\nf 8 7 10 9\nf 6 5 9 10\n");
    // a tower of four sides and nine floors; its upper half hangs on a bone that goes round
    let (mut pos, mut joints, mut weights, mut idx) = (vec![], vec![], vec![], vec![]);
    for i in 0..9u16 {
        let y = i as f32 * 0.25;
        for (x, z) in [(-0.3f32, -0.3f32), (0.3, -0.3), (0.3, 0.3), (-0.3, 0.3)] {
            pos.extend([x, y, z]);
            joints.extend([0u8, 1, 0, 0]);
            let w = ((y - 0.75) / 0.5).clamp(0.0, 1.0);
            weights.extend([1.0 - w, w, 0.0, 0.0f32])
        }
        if i < 8 {
            for k in 0..4u16 {
                let (a, b) = (i * 4 + k, i * 4 + (k + 1) % 4);
                idx.extend([a, a + 4, b, b, a + 4, b + 4])
            }
        }
    }
    let mut b: Vec<u8> = vec![];
    let mut views = vec![];
    let mut part = |x: Vec<u8>| {
        while b.len() % 4 != 0 {
            b.push(0)
        }
        views.push(json!({"buffer": 0, "byteOffset": b.len(), "byteLength": x.len()}));
        b.extend(x)
    };
    let f = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    part(f(&pos));
    part(joints.clone());
    part(f(&weights));
    part(idx.iter().flat_map(|x| x.to_le_bytes()).collect());
    let one = [1.0f32, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];
    let mut down = one;
    down[13] = -1.0;
    part(f(&[one, down].concat()));
    part(f(&[0.0, 1.0]));
    let h = 0.5f32.to_radians() * 80.0;
    part(f(&[0., 0., 0., 1., 0., 0., h.sin(), h.cos()]));
    put("tower.bin", &b);
    put(
        "tower.gltf",
        json!({
            "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0, 1]}],
            "nodes": [{"name": "Tower", "mesh": 0, "skin": 0}, {"name": "Foot", "children": [2]}, {"name": "Neck", "translation": [0, 1, 0]}],
            "skins": [{"joints": [1, 2], "inverseBindMatrices": 4}],
            "materials": [{"pbrMetallicRoughness": {"baseColorFactor": [0.9, 0.5, 0.1, 1], "metallicFactor": 0, "roughnessFactor": 0.6}}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2}, "indices": 3, "material": 0}]}],
            "animations": [{"channels": [{"sampler": 0, "target": {"node": 2, "path": "rotation"}}], "samplers": [{"input": 5, "output": 6}]}],
            "buffers": [{"uri": "tower.bin", "byteLength": b.len()}], "bufferViews": views,
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 36, "type": "VEC3"}, {"bufferView": 1, "componentType": 5121, "count": 36, "type": "VEC4"}, {"bufferView": 2, "componentType": 5126, "count": 36, "type": "VEC4"},
                {"bufferView": 3, "componentType": 5123, "count": idx.len(), "type": "SCALAR"}, {"bufferView": 4, "componentType": 5126, "count": 2, "type": "MAT4"},
                {"bufferView": 5, "componentType": 5126, "count": 2, "type": "SCALAR"}, {"bufferView": 6, "componentType": 5126, "count": 2, "type": "VEC4"},
            ],
        })
        .to_string()
        .as_bytes(),
    );
    put("cube.fbx", &std::fs::read(format!("{FILES}/cube.fbx.txt")).unwrap());
    let mut ply = String::from("ply\nformat ascii 1.0\nelement vertex 600\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nend_header\n");
    for i in 0..600 {
        let t = i as f64 * 0.05;
        ply += &format!("{} {} {} {} {} {}\n", t.cos() * (1.0 + t * 0.1), t * 0.15, t.sin() * (1.0 + t * 0.1), 255 - i * 255 / 600, i * 255 / 600, 120)
    }
    put("spiral.ply", ply.as_bytes());
    let at = |name: &str, t: f64, v: Value| {
        let f = film(W * 2, H * 2, |p, g, _| {
            let mut v = v;
            v["path"] = json!(dir.join(name));
            let o = add(p, g, "3d.model", v);
            let l = add(p, g, "3d.light", json!({"size": 80}));
            let a = add(p, g, "3d.light", json!({"type": "ambient", "intensity": 0.25}));
            scene(p, g, &[o, l, a], json!({}));
        });
        f.at(t)
    };
    let straight = at("tower.gltf", 0.0, json!({"turn": [10, 30, 0], "fit": 800}));
    let bent = at("tower.gltf", 1.0, json!({"turn": [10, 30, 0], "fit": 800}));
    assert!(psnr(&straight, &bent) < 25.0, "its upper half goes round");
    stored(
        vec![
            ("file-obj", at("house.obj", 0.0, json!({"turn": [15, 35, 0], "fit": 800}))),
            ("file-gltf", straight),
            ("file-gltf-bent", bent),
            ("file-fbx", at("cube.fbx", 0.0, json!({"turn": [20, 30, 0], "fit": 700}))),
            ("file-ply", at("spiral.ply", 0.0, json!({"turn": [20, 30, 0], "fit": 800, "dots": 14}))),
        ],
        "three_forms_stored",
    )
}
/// A small file that is a huge picture is no picture: it is told, and its surface has its colour.
#[test]
fn huge_pictures_are_left_out() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/three-huge");
    std::fs::create_dir_all(&dir).unwrap();
    let (w, h) = (9000usize, 9000usize);
    let mut o = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    chunk(&mut o, b"IHDR", &[&(w as u32).to_be_bytes()[..], &(h as u32).to_be_bytes()[..], &[1, 0, 0, 0, 0]].concat());
    chunk(&mut o, b"IDAT", &pn_media::zlib(&vec![0u8; h * (w / 8 + 1)]));
    chunk(&mut o, b"IEND", &[]);
    assert!(o.len() < 100_000, "{}", o.len());
    std::fs::write(dir.join("huge.png"), o).unwrap();
    std::fs::write(dir.join("small.png"), png(4, 4, &[[255, 255, 255]; 16])).unwrap();
    for (name, missing, seen) in [("huge", 1, [1.0, 0.0]), ("small", 0, [1.0, 0.0])] {
        std::fs::write(dir.join(format!("{name}.mtl")), format!("newmtl a\nKd 1 0 0\nPr 1\nmap_Kd {name}.png\n")).unwrap();
        std::fs::write(dir.join(format!("{name}.obj")), format!("mtllib {name}.mtl\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nusemtl a\nf 1/1 2/2 3/3\nf 1/1 3/3 4/2\n")).unwrap();
        let path = dir.join(format!("{name}.obj"));
        assert_eq!(three::assets::told(&path).unwrap()["missing_pictures"], missing, "{name}");
        let f = film(W, H, |p, g, _| {
            let o = add(p, g, "3d.model", json!({"path": path, "fit": 600}));
            let l = add(p, g, "3d.light", json!({"type": "ambient"}));
            scene(p, g, &[o, l], json!({}));
        });
        let c = f.at(0.0).at(160, 90);
        assert!(c[3] > 0.99 && c[0] > 0.5 * seen[0] && c[1] < 0.3, "{name}: {c:?}")
    }
}
/// A file that changes is another picture, also for whoever keeps pictures; one that is not there is said and nothing else is missing.
#[test]
fn a_file_that_changes_is_drawn_anew() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/three-change");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("m.obj");
    let write = |x: f64| std::fs::write(&path, format!("v 0 0 0\nv {x} 0 0\nv 0 1 0\nf 1 2 3\n")).unwrap();
    write(1.0);
    let f = film(W, H, |p, g, _| {
        let o = add(p, g, "3d.model", json!({"path": path.to_str().unwrap()}));
        let b = add(p, g, "3d.shape", json!({"position": [-500, 0, 0], "size": [100, 100, 100]}));
        scene(p, g, &[o, b], json!({}));
    });
    let (a, ka) = (f.at(0.0), f.plan(0.0).identity().unwrap().key);
    write(2.5);
    let (b, kb) = (f.at(0.0), f.plan(0.0).identity().unwrap().key);
    assert!(ka != kb && psnr(&a, &b) < 30.0);
    std::fs::remove_file(&path).unwrap();
    let (c, w) = f.told(0.0);
    assert!(w.iter().any(|w| w.contains("m.obj") && w.contains("not there")), "{w:?}");
    assert!(c.at(77, 90)[3] > 0.99, "what else stands there is drawn");
    write(1.0);
    assert!(max_diff(&f.at(0.0), &a) < 1e-6)
}
/// Behind several surfaces that are seen through it is as bright as without them, whichever of the lights was asked there.
#[test]
fn behind_what_is_seen_through_it_is_as_bright() {
    let shot = |planes: usize| {
        let f = film(W, H, |p, g, _| {
            let wall = add(p, g, "3d.shape", json!({"shape": "plane", "size": [4000, 4000, 1], "position": [0, 0, 500]}));
            let m = add(p, g, "mat.pbr", json!({"color": "#ffffff", "ior": 1, "rough": 100}));
            wire(p, g, m, wall, "material");
            let mut all = vec![wall];
            for i in 0..planes {
                all.push(add(p, g, "3d.shape", json!({"shape": "plane", "size": [3000, 2000, 1], "position": [0, 0, i as f64 * 50.0], "opacity": 0, "casts": false})))
            }
            let lamps = add(p, g, "3d.merge", json!({}));
            for (i, v) in [0.1, 0.25, 0.3, 0.05].iter().enumerate() {
                let l = add(p, g, "3d.light", json!({"type": if i == 1 { "ambient" } else { "sun" }, "position": [0, 0, -1000], "intensity": v}));
                connect_comp_nodes(p, g, l, lamps, i).unwrap()
            }
            all.push(lamps);
            scene(p, g, &all, json!({"samples": 256}));
        });
        let pic = f.at(0.0);
        (0..40).map(|i| f.light(&pic, 100 + i * 3, 90)[0]).sum::<f64>() / 40.0
    };
    for n in [0, 1, 4] {
        assert!((shot(n) - 0.7).abs() < 0.006, "{n}: {}", shot(n))
    }
}
/// The worst that is allowed is drawn, in a time that is told and bounded, and whole.
#[test]
fn the_worst_that_is_allowed_ends() {
    let lights = |p: &mut Project, g: Id| -> Vec<Id> {
        (0..2)
            .map(|k| {
                let m = add(p, g, "3d.merge", json!({}));
                for i in 0..8 {
                    let l = add(p, g, "3d.light", json!({"type": "point", "position": [i as f64 * 200.0 - 700.0, -500 + k * 900, -900], "size": 120, "intensity": 0.2}));
                    connect_comp_nodes(p, g, l, m, i).unwrap()
                }
                m
            })
            .collect()
    };
    let cases: Vec<(&str, Box<dyn Fn(&mut Project, Id) -> Vec<Id>>)> = vec![
        ("sixty-four planes that are seen through", Box::new(move |p, g| {
            let mut all = lights(p, g);
            for k in 0..8 {
                let m = add(p, g, "3d.merge", json!({}));
                for i in 0..8 {
                    let o = add(p, g, "3d.shape", json!({"shape": "plane", "size": [6000, 6000, 1], "position": [0, 0, (k * 8 + i) as f64 * 20.0], "opacity": 3}));
                    connect_comp_nodes(p, g, o, m, i).unwrap()
                }
                all.push(m)
            }
            all
        })),
        ("a room of mirrors", Box::new(move |p, g| {
            let mut all = lights(p, g);
            let o = add(p, g, "3d.shape", json!({"shape": "cube", "size": [3000, 3000, 6000]}));
            let b = add(p, g, "3d.shape", json!({"shape": "torus", "segments": 256, "size": [500, 500, 500]}));
            let m = add(p, g, "mat.pbr", json!({"metal": 100, "rough": 30, "color": "#f0f0f0"}));
            wire(p, g, m, o, "material");
            wire(p, g, m, b, "material");
            let s = add(p, g, "3d.sky", json!({}));
            all.extend([o, b, s]);
            all
        })),
    ];
    for (what, f) in cases {
        let film = film(3840, 2160, |p, g, _| {
            let all = f(p, g);
            scene(p, g, &all, json!({"samples": 1024, "bounces": 8}));
        });
        let t = std::time::Instant::now();
        let (pic, w) = film.told(0.0);
        println!("{what}: {:.1} s, {w:?}", t.elapsed().as_secs_f64());
        assert!(w.iter().all(|w| w.contains("samples of so many pixels")) && !w.is_empty(), "{w:?}");
        for (x, y) in [(10, 10), (3800, 20), (1900, 1080), (20, 2100), (3820, 2150)] {
            assert!(pic.at(x, y)[3] > 0.6 && pic.at(x, y)[0] > 0.001, "{what}: {x} {y} {:?}", pic.at(x, y))
        }
    }
}
/// Milliseconds of a picture, the first and then the middle of five: `tools/perf/quiet cargo test -p pn-render --test b_three -- --ignored --nocapture what_it_takes`.
#[test]
#[ignore]
fn what_it_takes() {
    let scene_of = |n: usize, samples: u32, lights: usize| {
        move |p: &mut Project, g: Id, _: Id| {
            let kinds = ["sphere", "cube", "torus"];
            let mut all: Vec<Id> = (0..n)
                .map(|i| add(p, g, "3d.shape", json!({"shape": kinds[i % 3], "segments": 128, "position": [(i % 4) as f64 * 350.0 - 520.0, (i / 4) as f64 * 350.0 - 350.0, 0], "turn": [20, 30, 0]})))
                .collect();
            // (every moment is another picture)
            keys(p, g, all[0], "turn", &[(0.0, [0.0; 4]), (2.0, [0.0, 90.0, 0.0, 0.0])]);
            for i in 0..lights {
                all.push(add(p, g, "3d.light", json!({"position": [i as f64 * 500.0 - 600.0, -800, -900], "size": 100})))
            }
            scene(p, g, &all, json!({"samples": samples}));
        }
    };
    for (w, h, n, samples, lights) in [(1920, 1080, 1, 16, 1), (1920, 1080, 6, 32, 2), (3840, 2160, 6, 32, 2), (3840, 2160, 6, 128, 2)] {
        let f = film(w, h, scene_of(n, samples, lights));
        let go = |i: usize| {
            let t = std::time::Instant::now();
            f.told(i as f64 * 0.2);
            t.elapsed().as_secs_f64() * 1e3
        };
        let first = go(0);
        let mut v: Vec<f64> = (1..6).map(go).collect();
        v.sort_by(f64::total_cmp);
        println!("{w}x{h}, {n} things, {samples} samples, {lights} lights: {first:.0} ms, then {:.0} ms", v[2])
    }
    for d3 in [false, true] {
        let go = |i: usize| {
            let v = json!({"text": "Pounce 三维", "size": 150, "weight": 900, "d3": d3, "d3_turn": [10, 30 + i, 0], "tracking": i});
            let t = std::time::Instant::now();
            title_at(v, 1.0);
            t.elapsed().as_secs_f64() * 1e3
        };
        let first = go(0);
        let mut v: Vec<f64> = (1..6).map(go).collect();
        v.sort_by(f64::total_cmp);
        println!("a title of eight letters at {}x{}, {}: {first:.0} ms, then {:.0} ms", W * 2, H * 2, if d3 { "bodies" } else { "flat" }, v[2])
    }
}
