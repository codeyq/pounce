//! Lines that are upright or level in the world are so in the photo: found in it, or drawn by a person. What is turned is the photo in space, with the parameters
//! that a clip has for it (rotation, pitch, yaw).
use super::*;
use pn_render::sizing::turned;

/// What is set right: the horizon alone, what stands, what lies, everything, or as much of everything as looks natural.
pub const WAYS: [&str; 5] = ["auto", "level", "vertical", "horizontal", "full"];
/// At most so many lines of a person.
pub const MOST_LINES: usize = 4;
/// What keeps them in a clip: not a parameter, for it changes nothing by itself.
const KEPT: &str = "upright_lines";
/// The lines that a person drew over a photo, [x1, y1, x2, y2] in shares of all of it.
pub fn lines(c: &Clip) -> Vec<[f64; 4]> {
    serde_json::from_str(c.video.text(KEPT)).unwrap_or_default()
}
pub(super) fn keep(c: &mut Clip, v: &Value) {
    let t = if v.is_array() { v.to_string() } else { String::new() };
    c.video.set_text(KEPT, &t)
}
/// A line of the photo from its middle, in heights of the photo (of the frame of its album where it keeps that: `Lies::camera`).
pub(super) type Line = [[f64; 2]; 2];
/// Degrees: rotation, pitch, yaw.
pub(super) type Turn = [f64; 3];
const MOST: Turn = [15.0, 30.0, 30.0];
/// Lines that lie are level within so many degrees, unless the photo looks at a wall: what goes away from the camera (a kerb, the edge of a roof) is level in the world
/// and not in the photo, and says nothing.
const LIES: f64 = 5.0;

fn through(l: &Line, t: &Turn) -> Line {
    let m = turned(t[0], t[1], t[2], 1.0);
    l.map(|p| {
        let q = m.apply([p[0], p[1], 1.0]);
        [q[0] / q[2], q[1] / q[2]]
    })
}
fn long(l: &Line) -> f64 {
    (l[1][0] - l[0][0]).hypot(l[1][1] - l[0][1])
}
/// Degrees from upright (or from level), -90 to 90.
fn off(l: &Line, stands: bool) -> f64 {
    let (x, y) = (l[1][0] - l[0][0], l[1][1] - l[0][1]);
    let (a, b) = if stands { (x, y) } else { (y, x) };
    let d = a.atan2(b).to_degrees();
    if d > 90.0 { d - 180.0 } else if d < -90.0 { d + 180.0 } else { d }
}
/// `sure`: a person says which lines they are.
pub(super) fn solve(lines: &[Line], way: &str, sure: bool) -> Option<Turn> {
    if sure { fitted(lines, way, true).map(|f| f.turn) } else { found_in(lines, way) }
}
fn found_in(lines: &[Line], way: &str) -> Option<Turn> {
    let by = |way| fitted(lines, way, false).map(|f| f.turn);
    if matches!(way, "level" | "horizontal") {
        return by(way);
    }
    // (most of what stands has to agree: the seams of clothes stand as well)
    let stands = fitted(lines, "vertical", false).filter(|f| f.off < 0.55);
    match way {
        // what lies is level when a wall is looked at: nearly all of it agrees. Else it goes away from the camera, and says nothing
        "full" => fitted(lines, "full", false).filter(|f| f.agree > 0.85 && f.lying > 0.8).map(|f| f.turn).or(stands.map(|f| f.turn)),
        // (what looks far up or down goes on to do so a little)
        "auto" => match stands.filter(|f| f.better > 0.25) {
            Some(Fit { turn: [r, p, _], .. }) => Some([r, p.clamp(-5.0, 5.0) + (p - p.clamp(-5.0, 5.0)) * 0.4, 0.0].map(|x| (x * 100.0).round() / 100.0)),
            None => fitted(lines, "auto", false).filter(|f| f.off < 0.55).map(|f| f.turn),
        },
        _ => stands.map(|f| f.turn),
    }
}
struct Fit {
    turn: Turn,
    /// How much of what there is does not agree, and by how much of it that is less than it was.
    off: f64,
    better: f64,
    /// Share of what lies that is level then, and how long that is, in heights of the photo.
    agree: f64,
    lying: f64,
}
/// A line that does not fit has little to say, unless a person says it.
fn fitted(lines: &[Line], way: &str, sure: bool) -> Option<Fit> {
    let known: Vec<(Line, bool, f64)> = lines
        .iter()
        .filter_map(|l| {
            let (v, h) = (off(l, true).abs(), off(l, false).abs());
            let stands = v < h;
            let near = if stands { 24.0 } else if way == "full" || way == "horizontal" { 14.0 } else { LIES };
            (sure || v.min(h) < near).then(|| (*l, stands, long(l)))
        })
        .filter(|x| sure || match way { "vertical" => x.1, "horizontal" => !x.1, _ => true })
        .collect();
    let all: f64 = known.iter().map(|x| x.2).sum();
    if known.is_empty() || !sure && (known.len() < 3 || all < 0.8) {
        return None;
    }
    // what may be turned
    let free: [bool; 3] = match way {
        // (one line says how far it is turned, and nothing of the space)
        _ if sure && known.len() == 1 => [true, false, false],
        "level" => [true, false, false],
        // what is done by itself is what is right of every photo: nothing leans, nothing is tilted
        "auto" | "vertical" => [true, known.iter().any(|x| x.1), false],
        "horizontal" => [true, false, true],
        _ => [true, known.iter().any(|x| x.1), known.iter().any(|x| !x.1)],
    };
    // little is done for little
    let stiff = if sure { 1e-5 } else if way == "auto" { 4e-4 } else { 6e-5 };
    let cost = |t: &Turn| -> f64 {
        known
            .iter()
            .map(|(l, stands, w)| {
                let e = off(&through(l, t), *stands);
                w / all * if sure { e * e } else { let e = e / 1.2; e * e / (1.0 + e * e) }
            })
            .sum::<f64>()
            + stiff * (t[0] * t[0] + 0.3 * (t[1] * t[1] + t[2] * t[2]))
    };
    let steps = |i: usize, n: i32| -> Vec<f64> { if free[i] { (-n..=n).map(|k| k as f64 / n as f64 * MOST[i] * 0.9).collect() } else { vec![0.0] } };
    let mut best = (cost(&[0.0; 3]), [0.0; 3]);
    let still = best.0;
    for r in steps(0, 13) {
        for p in steps(1, 12) {
            for y in steps(2, 12) {
                let t = [r, p, y];
                let c = cost(&t);
                if c < best.0 {
                    best = (c, t)
                }
            }
        }
    }
    let mut step = [1.0, 2.0, 2.0];
    while step[0] > 0.01 {
        let mut moved = false;
        for i in (0..3).filter(|i| free[*i]) {
            for s in [step[i], -step[i]] {
                let mut t = best.1;
                t[i] = (t[i] + s).clamp(-MOST[i], MOST[i]);
                let c = cost(&t);
                if c < best.0 - 1e-12 {
                    (best, moved) = ((c, t), true)
                }
            }
        }
        if !moved {
            step = step.map(|s| s * 0.5)
        }
    }
    let better = 1.0 - best.0 / still.max(1e-9);
    // a photo that would have to be turned as far as it goes looks at no wall; what stands is turned as far as that when it stands much better then
    if !sure && (best.1[2].abs() > 0.9 * MOST[2] || best.1[1].abs() > 0.9 * MOST[1] && !(way == "vertical" && better > 0.35)) {
        return None;
    }
    let lying: f64 = known.iter().filter(|x| !x.1).map(|x| x.2).sum();
    let level: f64 = known.iter().filter(|x| !x.1 && off(&through(&x.0, &best.1), false).abs() < 1.2).map(|x| x.2).sum();
    // what stands upright already does; where nothing agrees it is better as it was
    if !sure && best.0 >= still * 0.98 && still < 0.5 {
        best.1 = [0.0; 3]
    }
    (best.0 < still * 0.98 || still < if sure { 1e-3 } else { 0.5 }).then(|| Fit { turn: best.1.map(|x| (x * 100.0).round() / 100.0), off: best.0, better, agree: level / lying.max(1e-9), lying })
}

/// Rotation, pitch and yaw of each photo (nothing: it stays as it lies): found in it by a way, or by lines of a person ([[x1, y1, x2, y2], ...], 0 to 1 of the whole photo).
pub(super) fn of(app: &App, p0: &ProjectRef, list: &[Photo], v: &Value) -> Result<Vec<Option<Turn>>> {
    let wrong = || format!("upright: {v} is none of off, {}, or one to four lines [x1, y1, x2, y2] (0 to 1 of the photo) that are to be upright or level", WAYS.join(", "));
    if v.is_null() || v.as_str() == Some("off") {
        return Ok(vec![Some([0.0; 3]); list.len()]);
    }
    if let Some(l) = v.as_array() {
        let drawn: Vec<[f64; 4]> = l.iter().filter_map(|x| x.as_array()?.iter().filter_map(Value::as_f64).collect::<Vec<_>>().try_into().ok()).collect();
        ensure!(drawn.len() == l.len() && (1..=MOST_LINES).contains(&l.len()) && drawn.iter().flatten().all(|x| (0.0..=1.0).contains(x)), "{}", wrong());
        return list
            .iter()
            .map(|(s, c)| {
                let m = p0.media.get(&c.media).context("media")?;
                let l = Lies::of(s, c, m);
                let to = |x: f64, y: f64| [(x - 0.5) * l.size.0 * l.scale.0 / l.camera, (y - 0.5) * l.size.1 * l.scale.1 / l.camera];
                let lines: Vec<Line> = drawn.iter().map(|d| [to(d[0], d[1]), to(d[2], d[3])]).collect();
                ensure!(lines.iter().all(|l| long(l) > 0.02), "upright: a line is too short to say which way it goes");
                solve(&lines, "full", true).map(Some).with_context(|| format!("'{}' cannot be turned so far", m.name))
            })
            .collect();
    }
    let way = v.as_str().filter(|w| WAYS.contains(w)).with_context(wrong)?;
    // (of several photos those are set upright that say what is)
    let all: Vec<Result<Turn>> = list.iter().map(|x| found(app, p0, x, way)).collect();
    if list.len() == 1 || all.iter().all(|t| t.is_err()) {
        return all.into_iter().map(|t| t.map(Some)).collect();
    }
    all.iter().filter_map(|t| t.as_ref().err()).take(10).for_each(|e| crate::value::warn(format!("{e:#}")));
    Ok(all.into_iter().map(Result::ok).collect())
}
fn found(app: &App, p0: &ProjectRef, x: &Photo, way: &str) -> Result<Turn> {
    let (s, c) = x;
    // as it was recorded: not turned, not cropped
    let mut p = Project::clone(p0);
    let k = p.clip_mut(s.id, c.id)?;
    (k.video, k.enabled) = (Default::default(), true);
    if let Some(m) = p.media.get(&c.media).filter(|m| m.is_raw_photo()).map(|m| m.id) {
        p.media_mut(m)?.decode.raw.reduce = 4
    }
    let p: ProjectRef = std::sync::Arc::new(p);
    let of = p.seq(s.id).context("album")?.clone();
    let bare = of.clip(c.id).context("photo")?;
    // (edges of windows and doors are short: they are looked for in a picture that shows them, and in a smaller one where noise cuts them into pieces)
    for side in [1400, 640] {
        if let Some(t) = solve(&lines_of(app, &p, &of, bare, side)?, way, false) {
            return Ok(t);
        }
    }
    let name = p0.media.get(&c.media).map_or("", |m| m.name.as_str());
    bail!("there is nothing long and straight enough in '{name}' that says what is upright: upright = lines [[x1, y1, x2, y2]] that are, or straighten, vertical and horizontal by eye")
}
/// Straight edges of a photo as it is seen, in heights of it (`Lies::camera`) from its middle; looked for where its longer side has so many pixels.
fn lines_of(app: &App, p: &ProjectRef, s: &SequenceRef, c: &Clip, side: u32) -> Result<Vec<Line>> {
    let m = p.media.get(&c.media).context("media")?;
    let [x, y, w, h] = part(s, c, m);
    let k = side as f32 / (w * s.width as f32).max(h * s.height as f32);
    let size = [s.width, s.height].map(|v| ((v as f32 * k).round() as u32).clamp(2, 8192));
    let o = RenderOpts { only: Some(c.id), output: Some("srgb".into()), ..RenderOpts::new(size[0], size[1]) };
    let i = view::exact(app.engine.picture(&Plan::build(p, s, s.rate.snap_down(moment(s, c)), &o))?)?;
    // (where the photo ends is no edge of it)
    let cut = |at: f32, len: f32, n: u32| (((at * n as f32).ceil() as usize + 1).min(n as usize - 2), ((at + len) * n as f32).floor() as usize - 1);
    let ((x0, x1), (y0, y1)) = (cut(x, w, i.w), cut(y, h, i.h));
    ensure!(x1 > x0 + 32 && y1 > y0 + 32, "'{}' is too small to find lines in it", m.name);
    let luma = |p: &[f32; 4]| ((0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).clamp(0.0, 1.0) * 65535.0) as u16;
    let px = (y0..y1).flat_map(|r| i.px[r * i.w as usize + x0..r * i.w as usize + x1].iter().map(luma)).collect();
    let g = pn_vision::image::Gray::new(x1 - x0, y1 - y0, px);
    let l = Lies::of(s, c, m);
    let tall = i.h as f64 * l.camera / l.frame.1;
    let to = |q: &[f64; 2]| [(q[0] + x0 as f64 - i.w as f64 * 0.5) / tall, (q[1] + y0 as f64 - i.h as f64 * 0.5) / tall];
    Ok(pn_vision::lens::lines(&g, if side > 1000 { 0.04 } else { 0.06 }).iter().map(|e| [to(&e[0]), to(&e[1])]).collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A line about a place, so long and so many degrees from upright (from level).
    fn line(at: [f64; 2], long: f64, degrees: f64, stands: bool) -> Line {
        let (s, c) = degrees.to_radians().sin_cos();
        let d = if stands { [s * long * 0.5, c * long * 0.5] } else { [c * long * 0.5, s * long * 0.5] };
        [[at[0] - d[0], at[1] - d[1]], [at[0] + d[0], at[1] + d[1]]]
    }
    /// A yard between two houses, photographed upwards: what stands leans inwards, the walls go away from the camera on both sides.
    fn yard() -> Vec<Line> {
        let stands = (0..8).map(|i| { let x = i as f64 / 7.0 * 1.3 - 0.65; line([x, -0.1], 0.2, x * -17.0, true) });
        let walls = (0..24).map(|i| { let x = i as f64 / 23.0 * 1.3 - 0.65; line([x, -0.3 + 0.07 * (i % 5) as f64], 0.18, if x < 0.0 { 12.0 - (i % 4) as f64 } else { -13.0 + (i % 3) as f64 * 2.0 }, false) });
        stands.chain(walls).collect()
    }
    #[test]
    fn a_yard_does_not_fall_over() {
        let l = yard();
        for way in ["vertical", "full", "auto"] {
            let [r, p, y] = solve(&l, way, false).unwrap_or_else(|| panic!("{way} finds nothing"));
            println!("{way}: {r} {p} {y}");
            assert!(r.abs() < 0.8 && y == 0.0, "{way}: {r} {p} {y}");
            // what stands at the edges leans less than it did
            let lean = |t: &Turn| off(&through(&l[0], t), true).abs();
            assert!(lean(&[r, p, y]) < lean(&[0.0; 3]) * if way == "auto" { 0.8 } else { 0.4 }, "{way}: {} of {}", lean(&[r, p, y]), lean(&[0.0; 3]));
        }
    }
    /// A street: most of what lies goes away from the camera one way, the rest another. It is not turned sideways for that.
    #[test]
    fn a_street_is_no_wall() {
        let m = turned(0.0, 0.0, 16.0, 1.0).inverse();
        let back = |l: Line| l.map(|p| { let q = m.apply([p[0], p[1], 1.0]); [q[0] / q[2], q[1] / q[2]] });
        let l: Vec<Line> = (0..20).flat_map(|i| {
            let (x, y) = (i as f64 * 0.06 - 0.57, (i * 7 % 20) as f64 * 0.045 - 0.43);
            let lies = line([x, y], 0.2, 0.0, false);
            [line([x, -y], 0.15, 0.4 * ((i % 3) as f64 - 1.0), true), if i % 5 < 3 { back(lies) } else { lies }]
        }).collect();
        let t = solve(&l, "full", false).unwrap();
        println!("{t:?}");
        assert!(t.iter().all(|v| v.abs() < 1.0), "{t:?}");
    }
    /// A wall that is looked at from aside is set right in full.
    #[test]
    fn a_wall_is_looked_at() {
        let turn = [1.0, -4.0, 12.0];
        // lines that this turn sets right: from where they are right, backwards
        let m = turned(turn[0], turn[1], turn[2], 1.0).inverse();
        let back = |l: Line| l.map(|p| { let q = m.apply([p[0], p[1], 1.0]); [q[0] / q[2], q[1] / q[2]] });
        let l: Vec<Line> = (0..10).flat_map(|i| { let x = i as f64 * 0.12 - 0.54; [back(line([x, 0.1], 0.3, 0.0, true)), back(line([x, x * 0.6], 0.2, 0.0, false))] }).collect();
        let t = solve(&l, "full", false).unwrap();
        println!("{t:?}");
        assert!((0..3).all(|i| (t[i] - turn[i]).abs() < 1.0), "{t:?}");
    }
}
