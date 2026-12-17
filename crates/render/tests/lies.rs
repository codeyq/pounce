//! Where a place of the frame lies in the picture of a clip (`lies`): what is said is what the GPU draws, through every way in which a clip is moved. The picture tells its own places: red along x, green
//! along y.
mod common;
use common::*;
use pn_base::*;
use pn_color::Mat3;
use pn_model::*;
use pn_render::lies::{Alone, Shows};
use pn_render::*;
use pn_vision::camera::{CameraPath, Model, Motion};
use pn_vision::stabilize::{self, Settings, Stabilization};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 640;
const H: u32 = 360;
const MEDIA: u64 = 0x88aa_5678_9abc_def0;
/// A camera in a hand whose shutter rolls.
fn shaken(name: &str, model: Model, readout: f64) -> Stabilize {
    let motion = (0..120)
        .map(|i| {
            let t = i as f64;
            let (x, y, r) = (0.030 * (t * 1.9).sin(), 0.022 * (t * 2.3 + 1.0).sin(), 0.010 * (t * 1.3).cos());
            let m = Mat3([r.cos(), -r.sin(), x, r.sin(), r.cos(), y, 0.0, 0.0, 1.0]);
            Motion { m: if i == 0 { Mat3::ID } else { m }, confidence: 1.0, cut: false, sigma: 0.0, depth: None }
        })
        .collect();
    let path = CameraPath { first: 0, aspect: W as f64 / H as f64, model, readout, motion };
    let s = Stabilization::new(MEDIA, 0, FrameRate::new(24, 1), path, Settings { model, ..Default::default() }).unwrap();
    set_cache_dir(Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vision/lies")));
    let x = Stabilize { first: hash64(name.as_bytes(), std::process::id() as u64) as i64 & 0xffff_ffff, last: i64::MAX, ..Default::default() };
    let f = stabilize::file(MEDIA, 0, &x);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    s.save(&f).unwrap();
    x
}
#[test]
fn what_is_said_is_what_is_drawn() {
    let pic = Pic::from_fn(W as usize, H as usize, |x, y, _, _| [x * H as f32 / W as f32, y, 0.5, 1.0]);
    let t = FrameRate::new(24, 1).from_frame(17);
    let roll = shaken("roll", Model::Similarity, 0.6);
    let ways: [(&str, serde_json::Value, Option<&Stabilize>); 14] = [
        ("as it is", json!({}), None),
        ("moved and turned", json!({"zoom": [1.3, 0.9], "rotation": 23, "position": [50, -30], "anchor": [40, 10]}), None),
        ("turned in space", json!({"yaw": 35, "pitch": 20, "zoom": [1.5, 1.5]}), None),
        ("flipped", json!({"flip_h": true, "flip_v": true, "position": [30, 12]}), None),
        ("sized inside", json!({"input_zoom": [1.4, 1.2], "input_rotation": 15, "input_position": [30, -20], "input_flip_h": true}), None),
        ("a barrel", json!({"distort": -0.2}), None),
        ("a pincushion", json!({"distort": 0.6}), None),
        ("a wave", json!({"distort": -0.2, "distort_edge": 0.3}), None),
        ("a lens in a picture that is turned", json!({"distort": -0.15, "distort_edge": -0.1, "rotation": 30, "zoom": [1.2, 1.2], "yaw": 10}), None),
        ("a lens and a size inside", json!({"distort": -0.15, "input_zoom": [1.2, 1.2], "input_rotation": 10}), None),
        ("steadied, with its rows", json!({}), Some(&roll)),
        ("steadied, a lens, sized", json!({"distort": -0.1, "input_zoom": [1.1, 1.1], "zoom": [1.1, 1.1]}), Some(&roll)),
        ("half out of the frame", json!({"position": [300, 100], "distort": -0.1}), None),
        ("another shape", json!({"fit": 2, "distort": -0.1}), None),
    ];
    for (name, values, steady) in ways {
        let mut setup = Setup::new(W, H);
        setup.clip.stabilization = steady.cloned().map(Box::new);
        let m = setup.clip.media;
        Arc::make_mut(setup.p.media.get_mut(&m).unwrap()).info.fingerprint = MEDIA;
        for (k, x) in values.as_object().unwrap() {
            setup.clip.video.set_json(schemas::clip_video(), k, x, None).unwrap()
        }
        let (p, q) = setup.build();
        let (src, rate) = (pic.clone(), q.rate);
        let f = move |n: &Need| Some(frame_idx(&src, rate.to_frame(n.about())));
        let (drawn, _) = render_info(&Plan::build(&p, &q, t, &RenderOpts { transparent: true, ..opts(W, H) }), &f);
        let id = q.video[0].clips[0].id;
        let a = Alone::of(&p, &q, id).unwrap();
        let moment = a.at(17).remove(0);
        assert!(matches!(moment.shows, Shows::Recording { .. }));
        let l = moment.lies(17).unwrap();
        assert_eq!(l.plain(), !values.to_string().contains("distort") && steady.is_none(), "{name}");
        let (mut worst, mut there, mut back) = (0.0f64, 0, 0.0f64);
        for by in (4..H as usize - 12).step_by(12) {
            for bx in (4..W as usize - 12).step_by(12) {
                // (means of small blocks: code values are coarser than what is asked; whole ones only, as edges are soft)
                let (mut got, mut said, mut whole) = ([0.0; 2], [0.0; 2], true);
                for (i, j) in (0..16).map(|k| (bx + k % 4, by + k / 4)) {
                    let v = drawn.at(i, j);
                    let u = [(i as f64 + 0.5) / W as f64, (j as f64 + 0.5) / H as f64];
                    let s = l.source(u);
                    whole &= v[3] > 0.999 && s.is_some_and(|s| s.iter().all(|x| (0.01..0.99).contains(x)));
                    let s = s.unwrap_or([9.0; 2]);
                    (0..2).for_each(|c| { got[c] += v[c] as f64 / 16.0; said[c] += s[c] / 16.0 })
                }
                if !whole {
                    continue;
                }
                there += 1;
                worst = worst.max(((got[0] - said[0]) * W as f64).hypot((got[1] - said[1]) * H as f64));
                // and back from there
                let u = [(bx as f64 + 0.5) / W as f64, (by as f64 + 0.5) / H as f64];
                // (to a place that shows the same: a lens that folds the picture shows some of it twice)
                let from = l.source(u).unwrap();
                let r = l.frame(from).and_then(|r| l.source(r)).unwrap_or_else(|| panic!("{name}: no way back to {u:?}"));
                back = back.max(((r[0] - from[0]) * W as f64).hypot((r[1] - from[1]) * H as f64))
            }
        }
        println!("{name}: {there} blocks, off by {worst:.2} pixels, back by {back:.3}");
        assert!(there > 150 && worst < 0.6 && back < 0.05, "{name}: {there} blocks, {worst} {back}");
        // a box of the picture: whatever of it is seen lies in what is said, and that is no larger than it has to be
        let b = [0.35, 0.3, 0.6, 0.62];
        let [x0, y0, x1, y1] = l.holds(b).unwrap();
        let mut reach = [1.0f64, 1.0, 0.0, 0.0];
        for k in 0..(W / 4 * H / 4) {
            let u = [((k % (W / 4)) as f64 + 0.5) / (W / 4) as f64, ((k / (W / 4)) as f64 + 0.5) / (H / 4) as f64];
            if l.source(u).is_some_and(|s| (b[0]..b[2]).contains(&s[0]) && (b[1]..b[3]).contains(&s[1])) {
                assert!((x0 - 1e-6..=x1 + 1e-6).contains(&u[0]) && (y0 - 1e-6..=y1 + 1e-6).contains(&u[1]), "{name}: {u:?} is beside {:?}", [x0, y0, x1, y1]);
                reach = [reach[0].min(u[0]), reach[1].min(u[1]), reach[2].max(u[0]), reach[3].max(u[1])]
            }
        }
        let inside = [x0.max(0.0), y0.max(0.0), x1.min(1.0), y1.min(1.0)];
        assert!((0..4).all(|i| (reach[i] - inside[i]).abs() < 0.03), "{name}: {reach:?} {inside:?}");
    }
    let _ = std::fs::remove_file(stabilize::file(MEDIA, 0, &roll));
}
/// A clip is seen before it begins and behind its end while it goes over into others, however the transition lies at the cut, and at no other time.
#[test]
fn a_clip_is_asked_about_as_long_as_it_is_on_the_screen() {
    let r = FrameRate::new(24, 1);
    let f = |n: i64| r.from_frame(n);
    for align in [0.0f32, 0.3, 0.5, 1.0] {
        for (kind, dur) in [("cross_dissolve", 10), ("push", 7)] {
            let setup = Setup::new(W, H);
            let (p, q) = setup.build();
            let mut q = Sequence::clone(&q);
            let one = Clip { id: 901, start: f(0), dur: f(40), src_in: f(30), ..(*q.video[0].clips[0]).clone() };
            let head = Transition { kind: kind.into(), dur: f(dur), align, ..Default::default() };
            let two = Clip { id: 902, start: f(40), src_in: f(30), dur: f(40), head: Some(head), ..one.clone() };
            Arc::make_mut(&mut q.video[0]).clips = vec![Arc::new(one), Arc::new(two)];
            let q = Arc::new(q);
            for id in [901, 902] {
                let a = Alone::of(&p, &q, id).unwrap();
                let said: Vec<i64> = a.frames.clone().filter(|n| !a.at(*n).is_empty()).collect();
                // what the plan of the whole timeline draws
                let drawn: Vec<i64> = (-5..90).filter(|n| {
                    let mut on = false;
                    Plan::build(&p, &q, f(*n), &opts(W, H)).visit(&mut |_, l| on |= l.clip.id == id);
                    on
                }).collect();
                assert_eq!(said, drawn, "{kind} {align} {id}");
                for n in &said {
                    let m = a.at(*n).remove(0);
                    let want = f(*n - if id == 901 { 0 } else { 40 } + 30);
                    assert_eq!((m.t, m.shows), (f(*n), Shows::Recording { at: (want, 0), other: None }), "{kind} {align} {id} {n}");
                }
            }
        }
    }
}
