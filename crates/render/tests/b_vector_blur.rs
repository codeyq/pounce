//! clip-motion-blur: the blur of footage along the motion that is seen in it, and of a transform that is animated: both are as long as the speed times the
//! time the shutter is open.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::json;

const W: usize = 960;
const H: usize = 540;

fn light(v: f32) -> f64 {
    (v.max(0.0) as f64).powf(2.4)
}
/// A textured picture in which a bar `bar` px wide moves by `step` px a frame, or (`step` of the ground) everything.
fn moving(step: f32, ground: f32, t: f32) -> Pic {
    let px = 1.0 / H as f32;
    Pic::from_fn(W, H, |x, y, i, _| {
        let (gx, gy) = (x - ground * px * t, y);
        let g = 0.1 + 0.12 * fbm(gx * 22.0 + 9.0, gy * 22.0 + 9.0, 4, 3);
        let u = i as f32 + 0.5 - 480.0 - step * t;
        let m = (60.0 - u.abs() + 0.5).clamp(0.0, 1.0);
        let b = 0.8 + 0.12 * fbm((u + 200.0) * 0.07, y * 40.0, 3, 5);
        let c = g + (b - g) * m;
        [c, c, c, 1.0]
    })
}
fn shot(frames: &[FrameRef], fx: Vec<Effect>, at: i64) -> Pic {
    let mut s = Setup::new(W as u32, H as u32);
    s.clip.fx = fx;
    let (p, s) = s.build();
    let rate = s.rate;
    let look = |n: &Need| frames.get(rate.to_frame(n.about()).max(0) as usize).cloned();
    render_at(&p, &s, rate.from_frame(at), &opts(W as u32, H as u32), &look)
}
/// How long the blur of the edges of the bar is: of a box of length L the edge is a ramp of L, whose slope has the deviation L / √12. `bare`: the same
/// without a blur, whose own softness goes off.
fn lengths(p: &Pic, bare: &Pic, centre: f64) -> [f64; 2] {
    let mean = |p: &Pic| -> Vec<f64> { (0..W).map(|x| (0..H).map(|y| light(p.at(x, y)[1])).sum::<f64>() / H as f64).collect() };
    let spread = |v: &[f64], a: usize, b: usize| {
        let d: Vec<(f64, f64)> = (a..b).map(|i| (i as f64, (v[i + 1] - v[i]).abs())).collect();
        // (the texture of both sides has slopes of its own: those below a fiftieth of the largest do not count)
        let top = d.iter().map(|x| x.1).fold(0.0, f64::max);
        let d: Vec<(f64, f64)> = d.into_iter().map(|x| (x.0, if x.1 < top * 0.12 { 0.0 } else { x.1 })).collect();
        let n: f64 = d.iter().map(|x| x.1).sum();
        let m = d.iter().map(|x| x.0 * x.1).sum::<f64>() / n;
        d.iter().map(|x| (x.0 - m).powi(2) * x.1).sum::<f64>() / n
    };
    let (v, w) = (mean(p), mean(bare));
    [-1.0, 1.0].map(|side| {
        let mid = centre + side * 60.0;
        let (a, b) = ((mid - 55.0).max(1.0) as usize, (mid + 55.0) as usize);
        ((spread(&v, a, b) - spread(&w, a, b)).max(0.0) * 12.0).sqrt()
    })
}
#[test]
fn footage_is_blurred_by_speed_times_shutter() {
    for (step, shutter) in [(16.0f32, 50.0f64), (16.0, 100.0), (28.0, 50.0), (-20.0, 80.0), (20.0, 25.0)] {
        let fs: Vec<FrameRef> = (0..5).map(|i| frame_idx(&moving(step, 0.0, i as f32 - 2.0), i as i64)).collect();
        let bare = shot(&fs, vec![effect("vector_blur", json!({"shutter": 0}))], 2);
        let p = shot(&fs, vec![effect("vector_blur", json!({"shutter": shutter}))], 2);
        let want = (step as f64).abs() * shutter / 100.0;
        let got = lengths(&p, &bare, 480.0);
        println!("{step} px a frame, shutter {shutter} %: {got:?}, speed x shutter {want}");
        assert!(got.iter().all(|g| (g - want).abs() < 0.12 * want + 0.8), "{step} px, {shutter} %: {got:?} instead of {want}");
        // what stands still and is far from what moves stays as it was
        for (x, y) in [(40, 40), (120, 400), (900, 300)] {
            assert!((p.at(x, y)[1] - bare.at(x, y)[1]).abs() < 0.004, "{x},{y}: {} {}", p.at(x, y)[1], bare.at(x, y)[1]);
        }
    }
}
/// Everything moves: every pixel is the mean of the light along its way.
#[test]
fn a_pan_is_the_mean_along_its_way() {
    let step = 18.0f32;
    let fs: Vec<FrameRef> = (0..5).map(|i| frame_idx(&moving(step, step, i as f32 - 2.0), i as i64)).collect();
    let p = shot(&fs, vec![effect("vector_blur", json!({"shutter": 100}))], 2);
    let want = Pic::from_fn(W, H, |_, _, _, _| [0.0; 4]);
    let mut truth = want;
    let n = 32;
    for k in 0..n {
        let t = (k as f32 + 0.5) / n as f32 - 0.5;
        let q = moving(step, step, t);
        truth.px.iter_mut().zip(&q.px).for_each(|(a, b)| (0..3).for_each(|c| a[c] += light(b[c]) as f32 / n as f32));
    }
    truth.px.iter_mut().for_each(|c| *c = [c[0].powf(1.0 / 2.4), c[1].powf(1.0 / 2.4), c[2].powf(1.0 / 2.4), 1.0]);
    let inside = |p: &Pic| p.crop(60, 20, W - 120, H - 40);
    let (d, bare) = (psnr(&inside(&p), &inside(&truth)), psnr(&inside(&shot(&fs, vec![], 2)), &inside(&truth)));
    println!("a pan: {d:.1} dB, without a blur {bare:.1} dB");
    assert!(d > 38.0 && d > bare + 8.0, "{d} {bare}");
}
/// At the ends of the recording there is one neighbour: it stands for both.
#[test]
fn the_first_and_the_last_frame_are_blurred_too() {
    let step = 16.0f32;
    let fs: Vec<FrameRef> = (0..3).map(|i| frame_idx(&moving(step, 0.0, i as f32), i as i64)).collect();
    let bare = shot(&fs, vec![], 0);
    let p = shot(&fs, vec![effect("vector_blur", json!({"shutter": 100}))], 0);
    let got = lengths(&p, &bare, 480.0);
    assert!(got.iter().all(|g| (g - 16.0).abs() < 3.0), "{got:?}");
    // longer than is allowed it is no longer than that
    let fs: Vec<FrameRef> = (0..5).map(|i| frame_idx(&moving(30.0, 0.0, i as f32 - 2.0), i as i64)).collect();
    let bare = shot(&fs, vec![], 2);
    let p = shot(&fs, vec![effect("vector_blur", json!({"shutter": 100, "longest": 24}))], 2);
    let got = lengths(&p, &bare, 480.0);
    assert!(got.iter().all(|g| (g - 12.0).abs() < 2.5), "24 px@1080 are 12 here: {got:?}");
}
/// True shutter blur of an animated transform: the light of the picture at every instant of the open shutter.
#[test]
fn a_moved_picture_is_blurred_by_speed_times_shutter() {
    for (step, shutter) in [(16.0f64, 0.5f64), (16.0, 1.0), (30.0, 0.25)] {
        let mut s = Setup::new(W as u32, H as u32);
        let v = schemas::clip_video();
        let rate = s.rate;
        let end = rate.from_frame(48);
        s.clip.dur = end;
        s.clip.video.set_keys(v, "position", vec![Keyframe::vec(Time::ZERO, [-24.0 * step as f32, 0.0, 0.0, 0.0]), Keyframe::vec(end, [24.0 * step as f32, 0.0, 0.0, 0.0])]).unwrap();
        let still = Pic::from_fn(W, H, |_, _, i, _| { let c = if (i as f32 + 0.5 - 480.0).abs() < 60.0 { 0.9 } else { 0.1 }; [c, c, c, 1.0] });
        let f = frame(&still);
        s.clip.video.set_f(v, "motion_blur", shutter as f32).unwrap();
        let (p, q) = s.build();
        let o = opts(W as u32, H as u32);
        let img = render_at(&p, &q, rate.from_frame(24), &o, &{ let f = f.clone(); move |_: &Need| Some(f.clone()) });
        let mut t = Project::clone(&p);
        let id = q.video[0].clips[0].id;
        t.clip_mut(q.id, id).unwrap().video.set_f(v, "motion_blur", 0.0).unwrap();
        let t = std::sync::Arc::new(t);
        let bare = render_at(&t, t.seq(q.id).unwrap(), rate.from_frame(24), &o, &move |_: &Need| Some(f.clone()));
        let got = lengths(&img, &bare, 480.0);
        let want = step * shutter;
        println!("{step} px a frame, shutter {shutter}: {got:?} {want}");
        assert!(got.iter().all(|g| (g - want).abs() < 0.06 * want + 0.3), "{got:?} instead of {want}");
    }
}
/// A clip at twice its speed goes twice as far from frame to frame, and is blurred by as much; one whose frames stand for two each is blurred by the way between
/// two of them (judged on fcab7fa9).
#[test]
fn a_clip_at_another_speed_is_blurred_by_what_is_seen() {
    for (speed, want) in [(2.0f64, 12.0f64), (0.5, 6.0)] {
        let fs: Vec<FrameRef> = (0..9).map(|i| frame_idx(&moving(12.0, 0.0, i as f32 - 4.0), i as i64)).collect();
        let shot = |fx: Vec<Effect>, at: i64| {
            let mut s = Setup::new(W as u32, H as u32);
            s.clip.fx = fx;
            s.clip.speed = speed;
            let (p, s) = s.build();
            let rate = s.rate;
            let look = |n: &Need| fs.get(rate.to_frame(n.about()).max(0) as usize).cloned();
            render_at(&p, &s, rate.from_frame(at), &opts(W as u32, H as u32), &look)
        };
        let at = (4.0 / speed) as i64;
        let bare = shot(vec![effect("vector_blur", json!({"shutter": 0}))], at);
        let p = shot(vec![effect("vector_blur", json!({"shutter": 50}))], at);
        let got = lengths(&p, &bare, 480.0);
        println!("speed {speed}: {got:?}, {want}");
        assert!(got.iter().all(|g| (g - want).abs() < 0.12 * want + 0.8), "speed {speed}: {got:?} instead of {want}");
    }
}
/// A picture that turns, grows or is leant while the shutter is open: the mean of the light of the picture at every instant, as of one that is moved (judged on
/// fcab7fa9).
#[test]
fn a_turned_and_a_growing_picture_are_blurred_by_their_shutter() {
    let still = Pic::from_fn(W, H, |_, _, i, j| {
        let on = ((i / 60 + j / 60) % 2) as f32;
        [0.15 + 0.7 * on, 0.2 + 0.5 * on, 0.25 + 0.3 * on, 1.0]
    });
    let v = schemas::clip_video();
    for (param, a, b) in [("rotation", [0.0f32, 0.0, 0.0, 0.0], [144.0, 0.0, 0.0, 0.0]), ("zoom", [1.0, 1.0, 0.0, 0.0], [4.0, 4.0, 0.0, 0.0]), ("yaw", [-40.0, 0.0, 0.0, 0.0], [40.0, 0.0, 0.0, 0.0])] {
        let f = frame(&still);
        let shot = |shutter: f32, off: f64| {
            let mut s = Setup::new(W as u32, H as u32);
            let rate = s.rate;
            let end = rate.from_frame(48);
            s.clip.dur = end;
            s.clip.video.set_keys(v, param, vec![Keyframe::vec(Time::ZERO, a), Keyframe::vec(end, b)]).unwrap();
            // (the picture at another instant: its keyframes earlier by that)
            let shift = rate.frame_dur().mul_f64(off);
            let k: Vec<Keyframe> = s.clip.video.keys(param).unwrap().iter().map(|k| Keyframe { t: k.t - shift, ..*k }).collect();
            s.clip.video.set_keys(v, param, k).unwrap();
            s.clip.video.set_f(v, "motion_blur", shutter).unwrap();
            let (p, q) = s.build();
            let f = f.clone();
            render_at(&p, &q, rate.from_frame(24), &opts(W as u32, H as u32), &move |_: &Need| Some(f.clone()))
        };
        let got = shot(1.0, 0.0);
        let n = 48;
        let mut truth = Pic::from_fn(W, H, |_, _, _, _| [0.0; 4]);
        for k in 0..n {
            let q = shot(0.0, (k as f64 + 0.5) / n as f64 - 0.5);
            truth.px.iter_mut().zip(&q.px).for_each(|(a, b)| (0..3).for_each(|c| a[c] += light(b[c]) as f32 / n as f32));
        }
        truth.px.iter_mut().for_each(|c| *c = [c[0].powf(1.0 / 2.4), c[1].powf(1.0 / 2.4), c[2].powf(1.0 / 2.4), 1.0]);
        let (d, bare) = (psnr(&got, &truth), psnr(&shot(0.0, 0.0), &truth));
        println!("{param}: {d:.1} dB, without a blur {bare:.1} dB");
        assert!(d > 34.0 && d > bare + 7.0, "{param}: {d} {bare}");
    }
}
