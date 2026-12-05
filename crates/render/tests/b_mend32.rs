//! comp-deep: a deep picture lies in the frame that it is in, whatever it is merged with, held out by or moved to: pictures of every shape and size, at any size of the viewer.
mod common;
use common::*;
use pn_base::*;
use pn_media::DeepPicture;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 128;
const H: usize = 72;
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
struct Files(std::path::PathBuf);
impl Files {
    fn new(name: &str) -> Files {
        let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mend32-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Files(d)
    }
    fn file(&self, name: &str, d: &DeepPicture) -> String {
        let f = self.0.join(name);
        std::fs::write(&f, pn_media::encode_deep(d, true)).unwrap();
        f.to_string_lossy().into_owned()
    }
}
impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// The flat picture of what a graph makes, drawn `w` by `h`.
fn flat((w, h): (usize, usize), graph: &dyn Fn(&mut Project, Id) -> Id) -> Pic {
    let grey = Pic::flat(W, H, [0.0, 0.0, 0.0, 1.0]);
    let (p, s) = Setup::space(W as u32, H as u32, "rec709").build();
    let mut p = Project::clone(&p);
    let sid = s.id;
    let clip = s.video[0].clips[0].id;
    let (_, g) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
    let d = graph(&mut p, g);
    let f = add(&mut p, g, "deep.to_image", json!({}));
    wire(&mut p, g, d, f, "deep");
    connect_comp_nodes(&mut p, g, f, 0, 0).unwrap();
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    let f = frame_idx(&grey, 0);
    render_at(&p, &s, Time::ZERO, &RenderOpts { transparent: true, ..opts(w as u32, h as u32) }, &move |_: &Need| Some(f.clone()))
}
fn at(p: &Pic, x: f64, y: f64) -> [f32; 4] {
    p.px[((y * p.h as f64) as usize).min(p.h - 1) * p.w + ((x * p.w as f64) as usize).min(p.w - 1)]
}
fn near(a: [f32; 4], b: [f32; 4], tol: f32) -> bool {
    (0..4).all(|k| (a[k] - b[k]).abs() <= tol)
}
/// Pictures of nine shapes and sizes, each opaque in a depth of its own, merged in every order of two, one of them moved: what is seen is the nearer one where it is, else the farther one.
#[test]
fn merged_and_moved_in_any_order() {
    let dir = Files::new("shapes");
    let sizes = [(W, H), (H, H), (H, W), (2 * W, 2 * H), (W, 40), (30, 30), (200, 72), (33, 71), (W / 2, H / 2)];
    let mut bad = vec![];
    for (i, (aw, ah)) in sizes.iter().enumerate() {
        for (j, (bw, bh)) in sizes.iter().enumerate().filter(|x| x.0 != i) {
            let a = dir.file(&format!("a{i}.exr"), &DeepPicture::of(*aw, *ah, |_, _| vec![(2.0, 2.0, [0.8, 0.1, 0.1, 1.0])]));
            let b = dir.file(&format!("b{j}.exr"), &DeepPicture::of(*bw, *bh, |_, _| vec![(5.0, 5.0, [0.1, 0.1, 0.8, 1.0])]));
            // (px@1080: a quarter of the frame to the right, an eighth up)
            let by = if (i + j) % 2 == 0 { [480.0, -135.0] } else { [0.0, 0.0] };
            let size = [(W, H), (W / 2, H / 2)][(i * 3 + j) % 2];
            let of = |turned: bool| {
                flat(size, &|p, g| {
                    let (x, y) = (add(p, g, "deep.read", json!({"path": a})), add(p, g, "deep.read", json!({"path": b})));
                    let t = add(p, g, "deep.transform", json!({"offset": by}));
                    wire(p, g, x, t, "deep");
                    let m = add(p, g, "deep.merge", json!({}));
                    wire(p, g, if turned { y } else { t }, m, "a");
                    wire(p, g, if turned { t } else { y }, m, "b");
                    m
                })
            };
            let (one, other) = (of(false), of(true));
            // where each lies in the frame, as parts of it
            let lies = |w: usize, h: usize, by: [f64; 2]| {
                let k = (W as f64 / w as f64).min(H as f64 / h as f64);
                let (pw, ph) = (w as f64 * k / W as f64, h as f64 * k / H as f64);
                let (x, y) = ((1.0 - pw) * 0.5 + by[0] / 1920.0, (1.0 - ph) * 0.5 + by[1] / 1080.0);
                [x, y, x + pw, y + ph]
            };
            let (ra, rb) = (lies(*aw, *ah, by), lies(*bw, *bh, [0.0, 0.0]));
            for k in 0..400 {
                let (x, y) = (((k % 20) as f64 + 0.5) / 20.0, ((k / 20) as f64 + 0.5) / 20.0);
                let inside = |r: [f64; 4]| x > r[0] && x < r[2] && y > r[1] && y < r[3];
                let edge = |r: [f64; 4]| [x - r[0], x - r[2]].iter().any(|d| d.abs() < 0.04) || [y - r[1], y - r[3]].iter().any(|d| d.abs() < 0.06);
                if edge(ra) || edge(rb) {
                    continue;
                }
                let want = if inside(ra) { 1 } else if inside(rb) { 2 } else { 0 };
                for (p, how) in [(&one, "nearer first"), (&other, "farther first")] {
                    let c = at(p, x, y);
                    let is = if c[3] < 0.5 { 0 } else if c[0] > c[2] { 1 } else { 2 };
                    if is != want {
                        bad.push(format!("{aw}x{ah} over {bw}x{bh}, moved by {by:?}, {how}, at {x:.2} {y:.2}: {c:?}, not {want}"));
                        break;
                    }
                }
            }
        }
    }
    println!("{}", bad.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
    assert!(bad.is_empty(), "{} of them", bad.len());
}
/// Moved out of the frame and back: nothing of it is lost, also when it was merged with another one meanwhile.
#[test]
fn moved_out_and_back() {
    let dir = Files::new("back");
    let q = dir.file("q.exr", &DeepPicture::of(H, H, |i, j| vec![(1.0, 1.0, [i as f32 / H as f32, j as f32 / H as f32, 0.2, 1.0])]));
    let g_ = dir.file("g.exr", &DeepPicture::of(W, H, |_, _| vec![(5.0, 5.0, [0.0, 0.0, 0.6, 1.0])]));
    let one = |merged: bool, by: f64| {
        flat((W, H), &|p, g| {
            let r = add(p, g, "deep.read", json!({"path": q}));
            let t = add(p, g, "deep.transform", json!({"offset": [by, 0.0]}));
            wire(p, g, r, t, "deep");
            let mut last = t;
            if merged {
                let (r, m) = (add(p, g, "deep.read", json!({"path": g_})), add(p, g, "deep.merge", json!({})));
                wire(p, g, t, m, "a");
                wire(p, g, r, m, "b");
                last = m
            }
            let u = add(p, g, "deep.transform", json!({"offset": [-by, 0.0]}));
            wire(p, g, last, u, "deep");
            u
        })
    };
    for merged in [false, true] {
        let (a, b) = (one(merged, 0.0), one(merged, 1200.0));
        for (x, y) in [(0.3, 0.2), (0.5, 0.5), (0.7, 0.8)] {
            assert!(near(at(&a, x, y), at(&b, x, y), 0.01), "merged {merged} at {x} {y}: {:?}, not {:?}", at(&b, x, y), at(&a, x, y));
        }
    }
}
/// The colours that a picture gave to samples go with them, wherever they are moved and whatever they are merged with, and are those of the frame at their place then.
#[test]
fn colours_go_with_their_samples() {
    let dir = Files::new("colour");
    let q = dir.file("q.exr", &DeepPicture::of(H, H, |_, _| vec![(1.0, 1.0, [0.5, 0.5, 0.5, 1.0])]));
    let ground = dir.file("g.exr", &DeepPicture::of(W, H / 2, |_, _| vec![(5.0, 5.0, [0.0, 0.0, 0.6, 1.0])]));
    for size in [(W, H), (W / 2, H / 2), (2 * W, 2 * H)] {
        let seen = |by: f64, merged: bool| {
            flat(size, &|p, g| {
                let c = add(p, g, "custom", json!({}));
                mutate_comp(p, g, |_, x| {
                    x.find_mut(c).unwrap().params.set_text("code", "vec4(x, y, 0, 1)");
                    Ok(())
                })
                .unwrap();
                let r = add(p, g, "deep.read", json!({"path": q}));
                let n = add(p, g, "deep.recolor", json!({}));
                wire(p, g, r, n, "deep");
                wire(p, g, c, n, "color");
                let t = add(p, g, "deep.transform", json!({"offset": [by, 0.0]}));
                wire(p, g, n, t, "deep");
                if !merged {
                    return t;
                }
                let (r, m) = (add(p, g, "deep.read", json!({"path": ground})), add(p, g, "deep.merge", json!({})));
                wire(p, g, r, m, "a");
                wire(p, g, t, m, "b");
                m
            })
        };
        let still = seen(0.0, false);
        for (x, y) in [(0.3, 0.5), (0.5, 0.4), (0.7, 0.6)] {
            // (the picture is as bright as the place is far to the right and down)
            let c = at(&still, x, y);
            assert!((c[0].powf(2.4) - x as f32).abs() < 0.03 && (c[1].powf(2.4) - y as f32).abs() < 0.03, "{size:?} at {x} {y}: {c:?}");
        }
        // (moved by an eighth of the frame)
        for merged in [false, true] {
            let moved = seen(240.0, merged);
            for (x, y) in [(0.3, 0.5), (0.5, 0.4), (0.7, 0.6)] {
                let (a, b) = (at(&still, x, y), at(&moved, x + 0.125, y));
                assert!(near(a, b, 0.03) && a[3] > 0.9, "{size:?} merged {merged} at {x} {y}: {b:?}, not {a:?}");
            }
        }
    }
}
