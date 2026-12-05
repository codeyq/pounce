//! Lines that are upright or level in the world are so in the photo: found in it, or drawn by a person. What is turned is the photo in space, with the parameters
//! that a clip has for it (rotation, pitch, yaw).
use super::*;
use pn_render::sizing::turned;

/// What is set right: the horizon alone, what stands, what lies, everything, or as much of everything as looks natural.
pub const WAYS: [&str; 5] = ["auto", "level", "vertical", "horizontal", "full"];
/// A line of the photo from its middle, in heights of the frame.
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
/// `sure`: a person says which lines they are; else a line that does not fit has little to say.
pub(super) fn solve(lines: &[Line], way: &str, sure: bool) -> Option<Turn> {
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
    // a photo that would have to be turned as far as it goes looks at no wall
    if !sure && (1..3).any(|i| best.1[i].abs() > 0.9 * MOST[i]) {
        return None;
    }
    // nothing there agrees: better as it was
    (best.0 < still * 0.98 || still < 1e-3).then_some(best.1.map(|x| (x * 100.0).round() / 100.0))
}

/// Rotation, pitch and yaw of each photo: found in it by a way, or by lines of a person ([[x1, y1, x2, y2], ...], 0 to 1 of the whole photo).
pub(super) fn of(app: &App, p0: &ProjectRef, list: &[Photo], v: &Value) -> Result<Vec<Turn>> {
    let wrong = || format!("upright: {v} is none of off, {}, or one to four lines [x1, y1, x2, y2] (0 to 1 of the photo) that are to be upright or level", WAYS.join(", "));
    if v.is_null() || v.as_str() == Some("off") {
        return Ok(vec![[0.0; 3]; list.len()]);
    }
    if let Some(l) = v.as_array() {
        let drawn: Vec<[f64; 4]> = l.iter().filter_map(|x| x.as_array()?.iter().filter_map(Value::as_f64).collect::<Vec<_>>().try_into().ok()).collect();
        ensure!(drawn.len() == l.len() && (1..=4).contains(&l.len()) && drawn.iter().flatten().all(|x| (0.0..=1.0).contains(x)), "{}", wrong());
        return list
            .iter()
            .map(|(s, c)| {
                let m = p0.media.get(&c.media).context("media")?;
                let l = Lies::of(s, c, m);
                let to = |x: f64, y: f64| [(x - 0.5) * l.size.0 * l.scale.0 / l.frame.1, (y - 0.5) * l.size.1 * l.scale.1 / l.frame.1];
                let lines: Vec<Line> = drawn.iter().map(|d| [to(d[0], d[1]), to(d[2], d[3])]).collect();
                ensure!(lines.iter().all(|l| long(l) > 0.02), "upright: a line is too short to say which way it goes");
                solve(&lines, "full", true).with_context(|| format!("'{}' cannot be turned so far", m.name))
            })
            .collect();
    }
    let way = v.as_str().filter(|w| WAYS.contains(w)).with_context(wrong)?;
    list.iter().map(|x| found(app, p0, x, way)).collect()
}
fn found(app: &App, p0: &ProjectRef, x: &Photo, way: &str) -> Result<Turn> {
    let (s, c) = x;
    // as it was recorded: not turned, not cropped
    let mut p = Project::clone(p0);
    p.clip_mut(s.id, c.id)?.video = Default::default();
    let p: ProjectRef = std::sync::Arc::new(p);
    let of = p.seq(s.id).context("album")?.clone();
    let bare = of.clip(c.id).context("photo")?;
    let at = (of.clone(), std::sync::Arc::new(Clip::clone(bare)));
    let seen = white::Seen::of(app, &p, &white::Unit { photos: vec![at], group: 0 }, None)?;
    let g = pn_vision::image::Gray::new(seen.w as usize, seen.h as usize, seen.px.iter().map(|c| ((0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]).clamp(0.0, 1.0) * 65535.0) as u16).collect());
    let m = p0.media.get(&c.media).context("media")?;
    let l = Lies::of(&of, bare, m);
    // pixels of what was looked at, in heights of the frame
    let k = l.size.1 * l.scale.1 / l.frame.1 / seen.h as f64;
    let lines: Vec<Line> = pn_vision::lens::lines(&g, 0.06).iter().map(|e| e.map(|q| [(q[0] - seen.w as f64 * 0.5) * k, (q[1] - seen.h as f64 * 0.5) * k])).collect();
    solve(&lines, way, false).with_context(|| format!("there is nothing long and straight enough in '{}' that says what is upright: upright = lines [[x1, y1, x2, y2]] that are, or straighten, vertical and horizontal by eye", m.name))
}
