//! fx-face-age: how old each face that is found and followed (`pn_vision::landmarks`) looks, by a network that a person gave (`pn_vision::face_age`); every
//! face has its own amount. The network sees each face in a square of its own, eyes level; what it adds is put back inside a soft mask of the face (its
//! contour and forehead, within the square). Every pixel where that mask is 0 is written as it came, to the bit.
use super::*;
use pn_vision::landmarks;

pub(super) static M: Module = Module::new("fx.face_age", &[include_str!("face_age.metal")]);
/// The amount of each face by its place in the list, from -100 (younger) to 100 (older).
pub const AMOUNTS: [&str; landmarks::FACES] = ["face_1", "face_2", "face_3", "face_4"];
/// What each face is shown in where its mask is shown (linear Rec. 709, a little less than white): which slider is which face.
const SHOWN: [[f32; 3]; landmarks::FACES] = [[0.9, 0.25, 0.2], [0.2, 0.75, 0.3], [0.25, 0.45, 1.0], [0.9, 0.8, 0.2]];

/// `mix`: how much of the change is kept (the effect does it itself: outside of the faces nothing is mixed, and stays what it was).
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, p: &P, input: &Tex, space: ColorSpace, info: &mut RenderInfo, mix: f32) -> Result<Tex> {
    let shown = p.on("show_mask");
    let amounts = AMOUNTS.map(|id| p.pct(id).clamp(-1.0, 1.0));
    // an amount of 0 asks nothing of anybody: not the faces, not the network
    if !shown && amounts.iter().all(|a| *a == 0.0) {
        return Ok(input.clone());
    }
    let Some(found) = r.numbers(env, l, &pn_vision::mask::faces(), "face_age", info) else { return Ok(input.clone()) };
    let each = face::faces_of(&found);
    let to = onto_frame(env, l);
    let net = match shown {
        true => None,
        false => match networks::face_age(&env.plan.project) {
            Ok(n) => Some(n),
            Err(why) => {
                if !info.warnings.contains(&why) {
                    info.warn("network", why)
                }
                return Ok(input.clone());
            }
        },
    };
    let mut c = Ctx::new(cmd, env, l.local_t, space);
    let c = &mut c;
    let (w, h) = (input.width() as f32, input.height() as f32);
    let white = if pn_color::is_hdr(c.space) && c.space == c.env.plan.out { c.space.tf.encode(1.0) as f32 } else { 1.0 };
    let mut t = if shown { face::solid_of(c, input)? } else { input.clone() };
    for (n, amount) in amounts.into_iter().enumerate() {
        let Some((counts, pts)) = face::placed(&each, n, &to) else { continue };
        // (a face that comes or goes does so softly: its amount grows from nothing over the frames that it takes)
        let amount = amount * counts;
        if !shown && amount == 0.0 {
            continue;
        }
        let Some(sq) = Square::of(&pts) else { continue };
        // what is drawn: the face and its soft edge, where it is within the square
        let (lo, hi) = sq.reach(&pts);
        let lo = [lo[0].floor().clamp(0.0, w), lo[1].floor().clamp(0.0, h)];
        let size = [hi[0].ceil().clamp(0.0, w) - lo[0], hi[1].ceil().clamp(0.0, h) - lo[1]];
        if size[0] < 1.0 || size[1] < 1.0 {
            continue;
        }
        let mut data: Vec<[f32; 4]> = pts.chunks(2).map(|q| [q[0][0], q[0][1], q.get(1).map_or(0.0, |x| x[0]), q.get(1).map_or(0.0, |x| x[1])]).collect();
        data.push([0.0; 4]);
        let (gw, gh) = (size[0] as usize, size[1] as usize);
        let colour = SHOWN[n];
        let mut u = [[lo[0], lo[1], size[0], size[1]], [sq.o[0], sq.o[1], sq.x[0], sq.x[1]], [0.0, sq.k, mix, amount], [colour[0], colour[1], colour[2], white * counts]];
        let Some(net) = &net else {
            t = c.pass(&M, "fa_show").ins(&[input, &t]).u(&u).data(&data).like(&t)?;
            continue;
        };
        // the square as the network sees it, and what it makes of it
        let side = net.side();
        u[2][0] = side as f32;
        u[2][1] = sq.k / side as f32;
        let seen = net.room(c.env.q);
        c.pass(&M, "fa_seen").ins(&[&t]).u(&u).bufs(&[&seen]).dispatch(&[], side as usize, side as usize)?;
        let made = net.run(c.cmd, c.env.q, &seen);
        let o = c.pass(&M, "fa_copy").ins(&[&t]).like(&t)?;
        c.pass(&M, "fa_put").ins(&[&t]).u(&u).data(&data).bufs(&[&made]).dispatch(&[&o], gw, gh)?;
        t = o
    }
    Ok(t)
}
/// The side of the square in distances between the eyes, and the height of the eyes in it (from its top, of its side).
const SIDE: f32 = 4.0;
const EYES: f32 = 15.0 / 32.0;
/// The square in which a face is given to the network, in pixels of the frame (`pn_vision::forms::Form::side`): framed as aligned crops of faces are commonly
/// made (FFHQ), eyes level and a quarter of it apart, their middles at (3/8, 15/32) and (5/8, 15/32) of it, so that the chin and the forehead are inside.
struct Square {
    /// Its top left corner.
    o: [f32; 2],
    /// Its top edge: from the left corner to the right one.
    x: [f32; 2],
    /// Its side.
    k: f32,
}
impl Square {
    fn of(pts: &[[f32; 2]]) -> Option<Square> {
        let mean = |q: &landmarks::Part| {
            let v = &pts[q.0..q.0 + q.1];
            [v.iter().map(|x| x[0]).sum::<f32>() / v.len() as f32, v.iter().map(|x| x[1]).sum::<f32>() / v.len() as f32]
        };
        let (mut a, mut b, m) = (mean(&landmarks::LEFT_EYE), mean(&landmarks::RIGHT_EYE), mean(&landmarks::LIPS));
        let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        // the mouth is below the eyes, also of a face that is upside down
        if (b[0] - a[0]) * (m[1] - mid[1]) - (b[1] - a[1]) * (m[0] - mid[0]) < 0.0 {
            std::mem::swap(&mut a, &mut b)
        }
        let d = (b[0] - a[0]).hypot(b[1] - a[1]);
        if d < 4.0 || !d.is_finite() {
            return None;
        }
        let (k, x) = (SIDE * d, [(b[0] - a[0]) * SIDE, (b[1] - a[1]) * SIDE]);
        let y = [-x[1], x[0]];
        // the middle between the eyes is at (1/2, 15/32) of it
        Some(Square { o: [mid[0] - x[0] * 0.5 - y[0] * EYES, mid[1] - x[1] * 0.5 - y[1] * EYES], x, k })
    }
    /// What is drawn of a face: the corners of the square, and of its points, its forehead and their soft edge, where both are; in pixels of the frame.
    fn reach(&self, pts: &[[f32; 2]]) -> ([f32; 2], [f32; 2]) {
        let y = [-self.x[1], self.x[0]];
        let corners = [self.o, [self.o[0] + self.x[0], self.o[1] + self.x[1]], [self.o[0] + y[0], self.o[1] + y[1]], [self.o[0] + self.x[0] + y[0], self.o[1] + self.x[1] + y[1]]];
        let span = |v: &mut dyn Iterator<Item = [f32; 2]>| v.fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), q| ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])]));
        let (a, b) = span(&mut corners.into_iter());
        // the forehead (`fa_outline`): half of an ellipse on the ends of the contour, r across and 1.15 r up, lies within 1.53 r of their middle; the edge of the
        // mask is soft for 0.1 of half of the eye distance (k / 8) beyond the outline, and a pixel more
        let (c0, c1) = (pts[landmarks::CONTOUR.0], pts[landmarks::CONTOUR.0 + landmarks::CONTOUR.1 - 1]);
        let (m, r) = ([(c0[0] + c1[0]) * 0.5, (c0[1] + c1[1]) * 0.5], (c1[0] - c0[0]).hypot(c1[1] - c0[1]) * 0.5);
        let f = r * 1.53;
        let (c, d) = span(&mut pts.iter().copied().chain([[m[0] - f, m[1] - f], [m[0] + f, m[1] + f]]));
        let e = self.k / SIDE * 0.05 + 1.0;
        ([a[0].max(c[0] - e), a[1].max(c[1] - e)], [b[0].min(d[0] + e), b[1].min(d[1] + e)])
    }
}
