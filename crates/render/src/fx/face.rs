//! fx-face-retouch: faces by the points that were found of them (`pn_vision::landmarks`): skin, eyes, mouth, and their shape. What is not of a face does not change.
use super::*;
use pn_vision::landmarks::{self, POINTS};

pub(super) static M: Module = Module::new("fx.face", &[include_str!("face.metal")]);

pub(crate) fn run(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, p: &P, input: &Tex, space: ColorSpace, info: &mut RenderInfo) -> Result<Tex> {
    let Some(found) = r.numbers(env, l, &pn_vision::mask::faces(), "face", info) else { return Ok(input.clone()) };
    let to = onto_frame(env, l);
    let mut ctx = Ctx::new(cmd, env, l.local_t, space);
    let c = &mut ctx;
    let (w, h) = (input.width() as f32, input.height() as f32);
    let each = faces_of(&found);
    let which = p.i("which");
    let mut t = input.clone();
    let shown = p.on("show_mask");
    if shown {
        t = solid_of(c, input)?
    }
    for n in 0..landmarks::FACES {
        if which > 0 && which as usize != n + 1 {
            continue;
        }
        let Some((counts, pts)) = placed(&each, n, &to) else { continue };
        let mean = |q: &landmarks::Part| { let v = &pts[q.0..q.0 + q.1]; [v.iter().map(|x| x[0]).sum::<f32>() / v.len() as f32, v.iter().map(|x| x[1]).sum::<f32>() / v.len() as f32] };
        let (a, b, m) = (mean(&landmarks::LEFT_EYE), mean(&landmarks::RIGHT_EYE), mean(&landmarks::LIPS));
        let half = [(b[0] - a[0]) * 0.5, (b[1] - a[1]) * 0.5];
        let s = half[0].hypot(half[1]);
        if s < 2.0 {
            continue;
        }
        let mid = [(a[0] + b[0] + m[0]) / 3.0, (a[1] + b[1] + m[1]) / 3.0];
        // what is drawn: the face and a little around it
        let lo = [0, 1].map(|k| pts.iter().map(|q| q[k]).fold(f32::MAX, f32::min) - 1.2 * s);
        let hi = [0, 1].map(|k| pts.iter().map(|q| q[k]).fold(f32::MIN, f32::max) + 1.2 * s);
        // (the forehead is above all points)
        let lo = [lo[0].floor().clamp(0.0, w), (lo[1] - 1.6 * s).floor().clamp(0.0, h)];
        let size = [hi[0].ceil().clamp(0.0, w) - lo[0], hi[1].ceil().clamp(0.0, h) - lo[1]];
        if size[0] < 1.0 || size[1] < 1.0 {
            continue;
        }
        let white = if pn_color::is_hdr(c.space) && c.space == c.env.plan.out { c.space.tf.encode(1.0) as f32 } else { 1.0 };
        let v = |id: &str| p.pct(id);
        let u = [
            [lo[0], lo[1], size[0], size[1]],
            [mid[0], mid[1], half[0], half[1]],
            [counts, v("slim") * counts, v("jaw") * counts, v("nose") * counts],
            [v("eyes_size") * counts, v("lips_size") * counts, v("smooth"), v("shine")],
            [v("forehead"), v("cheeks"), v("blush_amount"), v("eyes_bright")],
            [v("eyes_clear"), v("eyes_circles"), v("lips_amount"), v("teeth")],
            c.linear_color(p.v("blush")),
            c.linear_color(p.v("lips")),
            [shown as u8 as f32, white, 0.0, 0.0],
        ];
        let mut data: Vec<[f32; 4]> = pts.chunks(2).map(|q| [q[0][0], q[0][1], q.get(1).map_or(0.0, |x| x[0]), q.get(1).map_or(0.0, |x| x[1])]).collect();
        data.push([0.0; 4]);
        let (gw, gh) = (size[0] as usize, size[1] as usize);
        if shown {
            c.pass(&M, "fc_show").ins(&[input]).u(&u).data(&data).dispatch(&[&t], gw, gh)?;
            continue;
        }
        // what is done to the picture where the face is, then its shape (the points are of the picture as it was)
        let touches = ["smooth", "shine", "forehead", "cheeks", "blush_amount", "eyes_bright", "eyes_clear", "eyes_circles", "lips_amount", "teeth"].iter().any(|i| p.f(i) != 0.0);
        if touches {
            let f1 = blur::gaussian(c, &t, s * 0.035, s * 0.035)?;
            let f2 = blur::gaussian(c, &t, s * 0.16, s * 0.16)?;
            let f3 = blur::gaussian(c, &t, s * 0.55, s * 0.55)?;
            let o = c.pass(&M, "fc_copy").ins(&[&t]).like(&t)?;
            c.pass(&M, "fc_retouch").ins(&[&t, &f1, &f2, &f3]).u(&u).data(&data).dispatch(&[&o], gw, gh)?;
            t = o
        }
        if ["slim", "jaw", "nose", "eyes_size", "lips_size"].iter().any(|i| p.f(i) != 0.0) {
            let o = c.pass(&M, "fc_copy").ins(&[&t]).like(&t)?;
            c.pass(&M, "fc_warp").ins(&[&t]).u(&u).data(&data).dispatch(&[&o], gw, gh)?;
            t = o
        }
    }
    Ok(t)
}
/// The faces of each frame that is shown (two where they are mixed), and how much that frame counts.
pub(super) type Each = Vec<(f32, Vec<Option<landmarks::Points>>)>;
pub(super) fn faces_of(found: &[(f32, Option<Arc<pn_vision::mask::Mask>>)]) -> Each {
    found.iter().map(|(k, m)| (*k, m.as_ref().map_or(vec![], |m| landmarks::of(m)))).collect()
}
/// Face `n` (its place in the list) in pixels of the frame: how much it counts, its points. Of two frames that are mixed, the face that both have lies between.
pub(super) fn placed(each: &Each, n: usize, to: &impl Fn([f32; 2]) -> [f32; 2]) -> Option<(f32, Vec<[f32; 2]>)> {
    let here: Vec<(f32, &landmarks::Points)> = each.iter().filter_map(|(k, v)| Some((*k, v.get(n)?.as_ref()?))).collect();
    let sum: f32 = here.iter().map(|x| x.0).sum();
    if sum <= 0.0 {
        return None;
    }
    let counts: f32 = here.iter().map(|x| x.0 * x.1.counts).sum::<f32>();
    let pts: Vec<[f32; 2]> = (0..POINTS).map(|i| to([0, 1].map(|k| here.iter().map(|(w, x)| x.p[i][k] * w).sum::<f32>() / sum))).collect();
    if pts.iter().any(|q| !q[0].is_finite() || !q[1].is_finite() || q[0].abs() > 1e5 || q[1].abs() > 1e5) {
        return None;
    }
    Some((counts, pts))
}
/// Nothing, as opaque as a picture.
pub(super) fn solid_of(c: &mut Ctx, t: &Tex) -> Result<Tex> {
    let z = c.pass(&repair::M, "rp_none").ins(&[t]).at(t.width(), t.height(), fmt::R16F)?;
    c.pass(&repair::M, "rp_show").ins(&[t, &z]).u(&[[1.0, 0.0, 0.0, 0.0]]).like(t)
}
