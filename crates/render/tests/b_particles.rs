//! Particles of compositions (comp-particles): what they look like against where they are, a replay that is the same whenever and however it is reached, stored pictures.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::*;
use pn_render::comp::particles::forget;
use pn_render::*;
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
/// A stream: an emitter and what its particles go through.
fn stream(p: &mut Project, g: Id, emitter: Value, through: &[(&str, Value)]) -> Id {
    let mut last = add(p, g, "particle.emitter", emitter);
    for (k, v) in through {
        let n = add(p, g, k, v.clone());
        wire(p, g, last, n, "particles");
        last = n
    }
    last
}
fn draw(p: &mut Project, g: Id, from: Id, v: Value) -> Id {
    let r = add(p, g, "particle.render", v);
    wire(p, g, from, r, "particles");
    out(p, g, r);
    r
}
struct Film(ProjectRef, SequenceRef, FrameRef);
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
    // four fields of colour
    let f = frame_rgba(&Pic::from_fn(w, h, |_, _, i, j| match (i < w as i32 / 2, j < h as i32 / 2) {
        (true, true) => [1.0, 0.0, 0.0, 1.0],
        (false, true) => [0.0, 1.0, 0.0, 1.0],
        (true, false) => [0.0, 0.0, 1.0, 1.0],
        _ => [1.0, 1.0, 0.0, 1.0],
    }));
    Film(p, s, f)
}
impl Film {
    fn plan(&self, t: f64) -> Plan {
        Plan::build(&self.0, &self.1, self.1.rate.snap_down(Time::from_secs(t)), &RenderOpts { transparent: true, ..opts(self.1.width, self.1.height) })
    }
    fn at(&self, t: f64) -> Pic {
        let f = self.2.clone();
        let (p, i) = render_info(&self.plan(t), &move |_: &Need| Some(f.clone()));
        assert!(i.warnings.is_empty(), "{:?}", i.warnings);
        p
    }
}
/// Where the light of a picture is, and how much of it there is.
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
const ONE: &str = r##"{"rate": 0, "burst": 1, "life": 100, "life_var": 0, "speed": 0, "speed_var": 0, "size": 120, "size_var": 0, "spread": 0, "fade_in": 0, "fade_out": 0}"##;
fn one(more: Value) -> Value {
    let mut v: Value = serde_json::from_str(ONE).unwrap();
    more.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
    v
}
/// A particle is where it is, as large as it is, of its colour; it moves as fast as it says; in space it is smaller the farther away, and in front hides what is behind.
#[test]
fn particles_are_seen_where_they_are() {
    // 120 px of 1080 lines are 20 here, across
    for (style, area) in [("dot", std::f64::consts::PI * 100.0), ("square", 400.0)] {
        let f = film(W, H, |p, g, _| {
            let s = stream(p, g, one(json!({"center": [0.25, 0.5], "color": "#ff0000", "color_end": "#ff0000"})), &[]);
            draw(p, g, s, json!({"style": style}));
        });
        let pic = f.at(1.0);
        let (m, a) = middle(&pic);
        assert!((m[0] - 80.0).abs() < 0.2 && (m[1] - 90.0).abs() < 0.2 && (a / area - 1.0).abs() < 0.04, "{style}: {m:?} {a} {area}");
        let c = pic.at(80, 90);
        assert!(c[0] > 0.98 && c[1] < 0.02 && c[3] > 0.99, "{c:?}");
    }
    // 600 px a second to the right are 100 here
    let f = film(W, H, |p, g, _| {
        let s = stream(p, g, one(json!({"center": [0.25, 0.5], "speed": 600, "angle": 0})), &[]);
        draw(p, g, s, json!({"style": "dot"}));
    });
    assert!((middle(&f.at(1.0)).0[0] - 180.0).abs() < 0.5, "{:?}", middle(&f.at(1.0)));
    // the same at any size of the frame
    let g = film(W * 2, H * 2, |p, g, _| {
        let s = stream(p, g, one(json!({"center": [0.25, 0.5], "speed": 600, "angle": 0})), &[]);
        draw(p, g, s, json!({"style": "dot"}));
    });
    assert!((middle(&g.at(1.0)).0[0] - 360.0).abs() < 1.0);
    // space: twice as far from the camera is half as large
    let d = 540.0 / 20f64.to_radians().tan();
    let at = |depth: f64| {
        let f = film(W, H, |p, g, _| {
            let s = stream(p, g, one(json!({"center": [0.5, 0.5], "depth": depth})), &[]);
            draw(p, g, s, json!({"style": "square", "space": "3d", "fov": 40}));
        });
        middle(&f.at(1.0)).1
    };
    let (here, there) = (at(0.0), at(d));
    assert!((here - 400.0).abs() < 12.0 && (there - 100.0).abs() < 8.0, "{here} {there}");
    assert!(at(-d - 10.0) == 0.0, "nothing is seen behind the camera");
    let f = film(W, H, |p, g, _| {
        let near = add(p, g, "particle.emitter", one(json!({"color": "#ff0000", "depth": -200})));
        let far = add(p, g, "particle.emitter", one(json!({"color": "#0000ff", "depth": 200})));
        let m = add(p, g, "particle.merge", json!({}));
        connect_comp_nodes(p, g, near, m, 0).unwrap();
        connect_comp_nodes(p, g, far, m, 1).unwrap();
        draw(p, g, m, json!({"style": "dot", "space": "3d"}));
    });
    assert!(f.at(1.0).at(160, 90)[0] > 0.9, "the nearer one lies over the farther one though it is born first");
    // the camera moves and turns
    let f = film(W, H, |p, g, _| {
        let s = stream(p, g, one(json!({})), &[]);
        draw(p, g, s, json!({"style": "dot", "space": "3d", "move": [600, 0]}));
    });
    assert!((middle(&f.at(1.0)).0[0] - 60.0).abs() < 0.5, "{:?}", middle(&f.at(1.0)).0);
}
/// Colours of a picture, pictures as particles, streaks, light that is added.
#[test]
fn pictures_are_particles_and_particles_are_pictures() {
    let f = film(W, H, |p, g, l| {
        let e = add(p, g, "particle.image", json!({"rate": 3000, "life": 100, "life_var": 0, "speed": 0, "size": 24, "size_var": 0, "fade_in": 0, "fade_out": 0}));
        wire(p, g, l, e, "image");
        draw(p, g, e, json!({"style": "dot"}));
    });
    let pic = f.at(2.0);
    for (x, y, want) in [(80, 45, [1.0, 0.0, 0.0]), (240, 45, [0.0, 1.0, 0.0]), (80, 135, [0.0, 0.0, 1.0]), (240, 135, [1.0, 1.0, 0.0])] {
        // (where there is one: they are many)
        let near = (-6i32..6).flat_map(|i| (-6i32..6).map(move |j| (i, j))).map(|(i, j)| pic.at((x + i) as usize, (y + j) as usize)).find(|c| c[3] > 0.99).unwrap_or_else(|| panic!("nothing at {x} {y}"));
        assert!((0..3).all(|k| (near[k] - want[k]).abs() < 0.03), "{x} {y}: {near:?}");
    }
    // a particle that is a picture: all of it, as wide as it is
    let f = film(W, H, |p, g, l| {
        let s = stream(p, g, one(json!({"size": 540})), &[]);
        let r = draw(p, g, s, json!({"style": "image"}));
        wire(p, g, l, r, "image");
    });
    let pic = f.at(1.0);
    assert!((middle(&pic).1 - 160.0 * 90.0).abs() < 200.0, "{:?}", middle(&pic));
    assert!(pic.at(100, 60)[0] > 0.95 && pic.at(220, 60)[1] > 0.95 && pic.at(100, 120)[2] > 0.95 && pic.at(100, 60)[1] < 0.05, "{:?}", pic.at(100, 60));
    // a streak is as long as its way in that time
    let f = film(W, H, |p, g, _| {
        let s = stream(p, g, one(json!({"center": [0.25, 0.5], "speed": 600, "angle": 0, "size": 24})), &[]);
        draw(p, g, s, json!({"style": "streak", "streak": 0.5}));
    });
    let pic = f.at(1.0);
    let row: Vec<usize> = (0..W).filter(|x| pic.at(*x, 90)[3] > 0.5).collect();
    let (a, b) = (row[0] as f64, *row.last().unwrap() as f64);
    assert!((b - 182.0).abs() < 2.0 && (a - 128.0).abs() < 2.0, "{a} {b}");
    // added light is a sum, and hides nothing
    let two = |blend: &str| {
        let f = film(W, H, |p, g, l| {
            let s = stream(p, g, one(json!({"burst": 2, "color": "#404040", "color_end": "#404040"})), &[]);
            let r = draw(p, g, s, json!({"style": "dot", "blend": blend}));
            wire(p, g, l, r, "below");
        });
        f.at(1.0).at(162, 88)
    };
    let (over, plus) = (two("over"), two("add"));
    assert!(over[1] < 0.3 && plus[1] > 0.95 && plus[0] > 0.2, "{over:?} {plus:?}");
}
/// AN: deterministic replay by seed. The same moment is the same picture, bit for bit: first or last, forwards, backwards, from what is kept and without it, at any frame
/// rate that has that moment; another seed is another one.
#[test]
fn a_replay_is_the_same_by_its_seed() {
    let graph = |seed: u32| {
        move |p: &mut Project, g: Id, _: Id| {
            let s = stream(
                p,
                g,
                json!({"region": "ellipse", "area": [300, 200, 100], "rate": 200, "life": 1.5, "spread": 120, "speed": 500, "size": 40, "color": "#ffd060", "color_end": "#ff2000", "spin": 90, "seed": seed}),
                &[
                    ("particle.gravity", json!({"strength": 500})),
                    ("particle.turbulence", json!({"strength": 600, "seed": seed})),
                    ("particle.vortex", json!({"strength": 200})),
                    ("particle.attract", json!({"strength": 200, "center": [0.8, 0.2]})),
                    ("particle.drag", json!({"amount": 0.3})),
                    ("particle.flock", json!({"range": 100})),
                    ("particle.bounce", json!({"shape": "box", "center": [0.5, 0.5], "area": [1700, 900, 0]})),
                    ("particle.spawn", json!({"count": 3, "life": 0.5})),
                ],
            );
            draw(p, g, s, json!({"space": "3d"}));
        }
    };
    let f = film(W, H, graph(3));
    let fresh = |t: f64| {
        forget();
        f.at(t)
    };
    let want: Vec<(f64, Pic)> = [3.0, 1.0, 2.0, 0.2, 1.04, 2.08].iter().map(|t| (*t, fresh(*t))).collect();
    forget();
    for (t, p) in want.iter().chain(want.iter().rev()).chain(&want) {
        assert!(f.at(*t).px == p.px, "{t}");
    }
    // another project with the same graph
    let again = film(W, H, graph(3));
    assert!(again.at(3.0).px == want[0].1.px);
    let other = film(W, H, graph(4));
    assert!(psnr(&other.at(3.0), &want[0].1) < 35.0, "another seed is another one");
    // of the emitter alone, of what it spawns, of the field
    let only = |e: u32, s: u32, t: u32| {
        let f = film(W, H, move |p, g, _| {
            let l = stream(p, g, json!({"rate": 100, "life": 1, "spread": 90, "speed": 400, "size": 40, "seed": e}), &[("particle.turbulence", json!({"strength": 300, "seed": t})), ("particle.spawn", json!({"count": 3, "seed": s}))]);
            draw(p, g, l, json!({"style": "dot"}));
        });
        f.at(2.0)
    };
    let base = only(1, 1, 1);
    assert!(only(1, 1, 1).px == base.px);
    for (what, p) in [("emitter", only(2, 1, 1)), ("spawn", only(1, 2, 1)), ("turbulence", only(1, 1, 2))] {
        assert!(psnr(&p, &base) < 35.0, "another seed of the {what} is another picture: {}", psnr(&p, &base))
    }
    assert!(want[0].1.px != want[1].1.px);
    // its name says what it is
    let name = |f: &Film, t: f64| f.plan(t).identity().unwrap().key;
    assert!(name(&f, 3.0) == name(&again, 3.0) && name(&f, 3.0) != name(&other, 3.0) && name(&f, 3.0) != name(&f, 2.0));
}
/// Every node that does something is seen to do it, and switched off it does not.
#[test]
fn every_node_does_something() {
    let base = json!({"region": "line", "area": [900, 0, 0], "rate": 120, "life": 3, "spread": 60, "speed": 300, "size": 40});
    let with = |through: &[(&str, Value)], off: bool| {
        let f = film(W, H, |p, g, _| {
            let s = stream(p, g, base.clone(), through);
            if off {
                mutate_comp(p, g, |_, c| {
                    c.nodes.iter_mut().filter(|n| n.kind.starts_with("particle.") && n.kind != "particle.emitter").for_each(|n| n.enabled = false);
                    Ok(())
                })
                .unwrap()
            }
            draw(p, g, s, json!({"style": "dot"}));
        });
        f.at(2.0)
    };
    let plain = with(&[], false);
    for k in ["gravity", "attract", "vortex", "turbulence", "drag", "flock", "spawn"].map(|k| format!("particle.{k}")) {
        let v = if k.ends_with("spawn") { json!({"when": "every"}) } else { json!({}) };
        assert!(psnr(&with(&[(&k, v.clone())], false), &plain) < 40.0, "{k} does nothing");
        assert!(with(&[(&k, v)], true).px == plain.px, "{k} is off");
    }
    let b = with(&[("particle.bounce", json!({"shape": "box", "center": [0.5, 0.5], "area": [1000, 300, 0]}))], false);
    // (what has gone through is put back, not only sent back)
    let inside = |p: &Pic| p.px.iter().enumerate().filter(|(i, c)| c[3] > 0.5 && ((i / W) as i32 - 90).abs() > 32).count();
    assert!(inside(&b) == 0 && inside(&plain) > 100, "{} {}", inside(&b), inside(&plain));
    // too many are told of
    let f = film(W, H, |p, g, _| {
        let s = stream(p, g, json!({"rate": 20000, "life": 10, "size": 2}), &[]);
        draw(p, g, s, json!({}));
    });
    let r = f.2.clone();
    let (_, i) = render_info(&f.plan(3.0), &move |_: &Need| Some(r.clone()));
    assert!(i.warnings.iter().any(|w| w.contains("particles at once")), "{:?}", i.warnings);
}
/// Stored pictures: a fountain that bounces, sparks of added light in space, a picture that falls apart.
#[test]
fn particles_are_the_stored_pictures() {
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    let shots: Vec<(&str, Pic)> = vec![
        ("fountain", {
            let f = film(W, H, |p, g, _| {
                let s = stream(p, g, json!({"center": [0.5, 0.9], "rate": 160, "life": 3, "spread": 30, "speed": 900, "size": 30, "color": "#80c0ff", "color_end": "#2060ff"}), &[("particle.gravity", json!({"strength": 800})), ("particle.bounce", json!({"shape": "floor", "center": [0.5, 0.92], "elastic": 50}))]);
                draw(p, g, s, json!({"style": "dot"}));
            });
            f.at(2.5)
        }),
        ("sparks", {
            let f = film(W, H, |p, g, _| {
                let s = stream(p, g, json!({"center": [0.5, 0.5], "rate": 0, "burst": 200, "life": 2, "spread": 360, "speed": 700, "size": 14, "color": "#ffd080", "color_end": "#ff3000", "seed": 11}), &[("particle.gravity", json!({"strength": 300})), ("particle.drag", json!({"amount": 0.6})), ("particle.spawn", json!({"when": "every", "every": 0.4, "count": 2, "life": 0.6, "speed": 60}))]);
                draw(p, g, s, json!({"style": "streak", "blend": "add", "space": "3d", "yaw": 20}));
            });
            f.at(1.0)
        }),
        ("dust", {
            let f = film(W, H, |p, g, l| {
                let e = add(p, g, "particle.image", json!({"rate": 1500, "life": 2, "speed": 100, "angle": 0, "spread": 40, "size": 18}));
                wire(p, g, l, e, "image");
                let t = add(p, g, "particle.turbulence", json!({"strength": 500, "scale": 300}));
                wire(p, g, e, t, "particles");
                draw(p, g, t, json!({}));
            });
            f.at(2.0)
        }),
    ];
    let mut sheet = Sheet::new(3, W, H);
    for (name, pic) in &shots {
        let pic = Pic { px: pic.px.iter().map(|c| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]).collect(), ..pic.clone() };
        let file = Path::new(DIR).join(format!("particles-{name}.png"));
        if bless {
            std::fs::write(&file, png(pic.w, pic.h, &pic.px.iter().map(|c| [0, 1, 2].map(|k| (c[k] * 255.0).round() as u8)).collect::<Vec<_>>())).unwrap();
        }
        let want = Pic::from_image(&pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display())));
        let d = max_diff(&pic, &want);
        assert!((want.w, want.h) == (pic.w, pic.h) && d <= 1.0 / 255.0, "{name}: {:.2} codes off", d * 255.0);
        sheet.add(*name, &pic)
    }
    if std::env::var_os("POUNCE_SHEETS").is_some() {
        println!("{}", sheet.save("particles_golden").display());
    }
}
/// A long while into a system: the first picture, and the ones behind it. (Measured; `tools/perf/quiet`.)
#[test]
fn the_next_picture_is_near() {
    let f = film(W, H, |p, g, _| {
        let s = stream(p, g, json!({"rate": 1000, "life": 5, "spread": 360}), &[("particle.turbulence", json!({})), ("particle.gravity", json!({}))]);
        draw(p, g, s, json!({}));
    });
    forget();
    let t = std::time::Instant::now();
    f.at(6.0);
    let first = t.elapsed();
    let t = std::time::Instant::now();
    (1..=10).for_each(|i| drop(f.at(6.0 + i as f64 / 25.0)));
    let next = t.elapsed() / 10;
    println!("first {first:.1?}, then {next:.1?} each (5000 particles)");
    assert!(next < first, "{next:?} {first:?}");
}
