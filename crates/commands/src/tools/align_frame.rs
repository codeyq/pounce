//! Pictures put in line in the frame (clip-align): an edge or the middle of each lands on the frame, on the title-safe area, or on another
//! picture, or pictures lie at even distances. What is measured is what is seen of a clip at one moment: its picture moved, sized, turned and
//! cropped as the renderer does it (`pn_render::geometry`), of a title the letters and their box, of a shape or another composition what it draws. What is turned is
//! measured by its outline, not by the corners of the box around it. A picture that is smaller, moved or turned inside of its own frame (input sizing) is measured as far as
//! that frame shows it; values that follow a formula count as what comes out of it.
//! Only the position changes; with keyframes it
//! gets one at that moment.
use super::*;
use pn_model::schemas::cv;
use pn_render::titles;

pub(super) const ANCHORS: [&str; 6] = ["left", "center", "right", "top", "middle", "bottom"];
pub(super) const SPACING: [&str; 7] = ["space", "left", "center", "right", "top", "middle", "bottom"];

/// What is seen of a clip in the frame at `t`: left, top, right, bottom in pixels of the timeline.
pub(crate) fn seen(app: &App, p: &Project, seq: &Sequence, c: &Clip, t: Time) -> Result<[f64; 4]> {
    let s = schemas::clip_video();
    let linked = pn_model::links::resolved(p, seq, c, t).map(|x| x.0);
    let c = linked.as_ref().unwrap_or(c);
    let lt = c.local_time(t);
    ensure!(!c.video.b(s, cv::CROP_STAYS, lt), "{} '{}': its crop stays in the frame (crop stays=true), so what is seen of it does not move with its position: set stays=false first", cid(c.id), c.name);
    let (w, h) = (seq.width.max(1), seq.height.max(1));
    if c.kind == ClipKind::Title {
        let b = titles::measure(seq, c, t, w, h);
        ensure!(b.ink.w > 0.0 && b.ink.h > 0.0, "{} '{}' has no text: nothing is drawn to align", cid(c.id), c.name);
        let mut r = [b.ink.x, b.ink.y, b.ink.r(), b.ink.b()];
        for x in b.background.iter().chain(&b.accent) {
            r = [r[0].min(x.x), r[1].min(x.y), r[2].max(x.r()), r[3].max(x.b())];
        }
        let r = [r[0] + b.moved.x, r[1] + b.moved.y, r[2] + b.moved.x, r[3] + b.moved.y];
        let m = pn_render::geometry(c, lt, w as f64, h as f64, seq, w, h).inv.inverse();
        let uv = [r[0] as f64 / w as f64, r[1] as f64 / h as f64, r[2] as f64 / w as f64, r[3] as f64 / h as f64];
        let sized = pn_render::sizing::to_picture(c, lt, seq, w as f64, h as f64);
        // (letters that reach beyond the frame are drawn as far as it)
        if (!upright(&m) || sized.as_ref().is_some_and(|x| !upright(x))) && uv[0] >= 0.0 && uv[1] >= 0.0 && uv[2] <= 1.0 && uv[3] <= 1.0 {
            let mut still = c.clone();
            ["shadow", "glow", "anim_in", "anim_out", "anim_hold", "roll", "stroke_width", "stroke2_width", "stroke3_width"].into_iter().for_each(|id| still.gen_params.reset(id));
            let edge = drawn(app, seq, &still, t, WHOLE, true)?;
            return Ok(through(&m, &framed(sized.as_ref(), edge, WHOLE, c)?));
        }
        return Ok(through(&m, &framed(sized.as_ref(), corners(uv), WHOLE, c)?));
    }
    let (sw, sh) = match c.kind {
        ClipKind::Media => {
            let m = p.media.get(&c.media).with_context(|| format!("{} '{}': its media is gone", cid(c.id), c.name))?;
            let v = m.info.video.get(c.stream as usize).or(m.info.video.first()).with_context(|| format!("{} '{}' has no picture", cid(c.id), c.name))?;
            (v.width.max(1) as f64, v.height.max(1) as f64)
        }
        ClipKind::Compound | ClipKind::Multicam => p.seq(c.sequence).map_or((w as f64, h as f64), |q| (q.width.max(1) as f64, q.height.max(1) as f64)),
        _ => (w as f64, h as f64),
    };
    let g = pn_render::geometry(c, lt, sw, sh, seq, w, h);
    ensure!(g.size.0 > 1e-6 && g.size.1 > 1e-6, "{} '{}' has no size in the frame (zoom 0)", cid(c.id), c.name);
    // crop: pixels of the timeline of the picture as it is fitted, before its transform (`pn_render::layer`)
    let crop = c.video.get(s, cv::CROP, lt).map(f64::from);
    let (fw, fh) = if crop == [0.0; 4] { (1.0, 1.0) } else { super::everyday::fitted(p, seq, c, lt) };
    let part = [crop[0] / fw, crop[2] / fh, 1.0 - crop[1] / fw, 1.0 - crop[3] / fh].map(|x| x.clamp(0.0, 1.0));
    let m = g.inv.inverse();
    let sized = pn_render::sizing::to_picture(c, lt, seq, sw, sh);
    // (cropped is what its frame shows)
    let all = if sized.is_some() { WHOLE } else { part };
    let edge = match () {
        _ if part[0] >= part[2] || part[1] >= part[3] => vec![],
        _ if c.kind == ClipKind::Comp => drawn(app, seq, c, t, all, !upright(&m) || sized.as_ref().is_some_and(|x| !upright(x)))?,
        _ => corners(all),
    };
    ensure!(!edge.is_empty(), "{} '{}' is cropped away: nothing of it is seen to align", cid(c.id), c.name);
    Ok(through(&m, &framed(sized.as_ref(), edge, part, c)?))
}
const WHOLE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];
/// Places of a picture where its input sizing takes them in its frame, as far as `part` of that frame shows them.
fn framed(sized: Option<&pn_color::Mat3>, edge: Vec<[f64; 2]>, part: [f64; 4], c: &Clip) -> Result<Vec<[f64; 2]>> {
    let Some(m) = sized.map(|m| m.inverse()) else { return Ok(edge) };
    let to = |p: &[f64; 2]| {
        let q = m.apply([p[0], p[1], 1.0]);
        [q[0] / q[2], q[1] / q[2]]
    };
    let seen = cut(hull(edge.iter().map(to).collect()), part);
    ensure!(!seen.is_empty(), "{} '{}' is moved out of its own frame (input sizing): nothing of it is seen to align", cid(c.id), c.name);
    Ok(seen)
}
/// The outline around places, in order.
fn hull(mut v: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    v.retain(|p| p.iter().all(|x| x.is_finite()));
    v.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let side = |v: &mut dyn Iterator<Item = [f64; 2]>| {
        let mut h: Vec<[f64; 2]> = vec![];
        for p in v {
            while let [.., a, b] = h[..]
                && (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) <= 0.0
            {
                h.pop();
            }
            h.push(p)
        }
        h.pop();
        h
    };
    let mut out = side(&mut v.iter().copied());
    out.extend(side(&mut v.iter().rev().copied()));
    out
}
/// What of an outline lies in a part of the frame.
fn cut(mut v: Vec<[f64; 2]>, part: [f64; 4]) -> Vec<[f64; 2]> {
    for (axis, at, sign) in [(0, part[0], 1.0), (1, part[1], 1.0), (0, part[2], -1.0), (1, part[3], -1.0)] {
        let far = |p: &[f64; 2]| (p[axis] - at) * sign;
        let mut out = vec![];
        for (i, b) in v.iter().enumerate() {
            let a = &v[(i + v.len() - 1) % v.len()];
            let (x, y) = (far(a), far(b));
            if (x < 0.0) != (y < 0.0) {
                let k = x / (x - y);
                out.push([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k])
            }
            if y >= 0.0 {
                out.push(*b)
            }
        }
        v = out
    }
    v
}
/// It lies in the frame as it was drawn: moved and sized, not turned or tilted.
fn upright(m: &pn_color::Mat3) -> bool {
    let k = m.0[0].abs().max(m.0[4].abs()) * 1e-7;
    [1, 3, 6, 7].iter().all(|i| m.0[*i].abs() <= k)
}
fn corners(uv: [f64; 4]) -> Vec<[f64; 2]> {
    vec![[uv[0], uv[1]], [uv[2], uv[1]], [uv[2], uv[3]], [uv[0], uv[3]]]
}
/// What a composition or a title draws at `t` in a part of its frame (left, top, right, bottom): places on the outline of everything that covers, to a part of a pixel; the outermost
/// of every row and column. `fine`: drawn larger than the frame where that is small, for what is turned. Empty: nothing in that part.
fn drawn(app: &App, seq: &Sequence, c: &Clip, t: Time, part: [f64; 4], fine: bool) -> Result<Vec<[f64; 2]>> {
    // the clip by itself, as it comes out of its composition
    let alone = Clip { video: Default::default(), fx: vec![], grade: None, stabilization: None, head: None, tail: None, fade_in: Time::ZERO, fade_out: Time::ZERO, enabled: true, link: 0, ..c.clone() };
    let mut q = Sequence { video: vec![], audio: vec![], subs: vec![], grade: None, sizing: Default::default(), fx: vec![], ..seq.clone() };
    q.video.push(Arc::new(Track { id: 1, clips: vec![Arc::new(alone)], ..Default::default() }));
    let (w, h) = (seq.width.max(1), seq.height.max(1));
    let k = if fine { (4096 / w.max(h)).clamp(1, 4) } else { 1 };
    let o = pn_render::RenderOpts { raw: true, transparent: true, unfinished: true, hide_subtitles: true, only: Some(c.id), ..pn_render::RenderOpts::new(w * k, h * k) };
    let i = pn_gpu::autorelease(|| app.engine.render_frame(&Arc::new(q), t, &o))?;
    let (w, h) = (i.w as usize, i.h as usize);
    let most = i.px.iter().take(w * h).fold(0f32, |m, c| m.max(c[3]));
    ensure!(most > 1e-3, "nothing is seen of {} '{}' at {}: its composition draws nothing there", cid(c.id), c.name, tc(seq, t));
    let at = |x: usize, y: usize| i.px[y * w + x][3] / most;
    let range = |from: f64, to: f64, n: usize| (from * n as f64).floor() as usize..((to * n as f64).ceil() as usize).min(n);
    let (xs, ys) = (range(part[0], part[2], w), range(part[1], part[3], h));
    let mut out: Vec<[f64; 2]> = vec![];
    // (an edge lies inside of the pixel that is covered in part; one that is covered whole is covered up to its corners)
    let on = |a: f32| a > 0.02;
    let free = |a: f32| 1.0 - a.clamp(0.0, 1.0) as f64;
    let mut put = |x: f64, y: f64| out.push([(x / w as f64).clamp(part[0], part[2]), (y / h as f64).clamp(part[1], part[3])]);
    for y in ys.clone() {
        let (Some(a), Some(b)) = (xs.clone().find(|x| on(at(*x, y))), xs.clone().rfind(|x| on(at(*x, y)))) else { continue };
        for (x, v) in [(a as f64 + free(at(a, y)), at(a, y)), (b as f64 + 1.0 - free(at(b, y)), at(b, y))] {
            let full = v > 0.98;
            (if full { vec![0.0, 1.0] } else { vec![0.5] }).into_iter().for_each(|d| put(x, y as f64 + d))
        }
    }
    for x in xs {
        let (Some(a), Some(b)) = (ys.clone().find(|y| on(at(x, *y))), ys.clone().rfind(|y| on(at(x, *y)))) else { continue };
        put(x as f64 + 0.5, a as f64 + free(at(x, a)));
        put(x as f64 + 0.5, b as f64 + 1.0 - free(at(x, b)))
    }
    Ok(out)
}
/// The box in the frame around places of a layer.
fn through(m: &pn_color::Mat3, at: &[[f64; 2]]) -> [f64; 4] {
    at.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
        let q = m.apply([p[0], p[1], 1.0]);
        let (x, y) = (q[0] / q[2], q[1] / q[2]);
        [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
    })
}
/// Where an anchor lies on a box, and on which axis.
fn on(b: &[f64; 4], anchor: &str) -> (usize, f64) {
    match anchor {
        "left" => (0, b[0]),
        "right" => (0, b[2]),
        "center" => (0, (b[0] + b[2]) / 2.0),
        "top" => (1, b[1]),
        "bottom" => (1, b[3]),
        _ => (1, (b[1] + b[3]) / 2.0),
    }
}
fn round(b: [f64; 4]) -> Vec<f64> {
    b.iter().map(|x| (x * 1000.0).round() / 1000.0).collect()
}
fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
/// Something of a clip follows a formula: where it is seen now says whether it came to where it should, or how much further it has to be put; one whose place does not
/// depend on what is put there is not moved, and that is said.
#[allow(clippy::too_many_arguments)]
fn by_formula(app: &App, p: &mut Project, seq: Id, id: Id, t: Time, boxes: &[(Id, [f64; 4])], d: [f64; 2], put: &mut dyn FnMut(&mut Project, [f64; 2]) -> Result<()>) -> Result<()> {
    let was = boxes.iter().find(|b| b.0 == id).map_or([0.0; 4], |b| b.1);
    let moved = |p: &Project| -> Result<[f64; 2]> {
        let s = p.seq(seq).context("timeline")?.clone();
        let c = s.clip(id).context("clip")?;
        let b = seen(app, p, &s, c, t.clamp(c.start, (c.end() - Time(1)).max(c.start)))?;
        Ok([(b[0] + b[2] - was[0] - was[2]) / 2.0, (b[1] + b[3] - was[1] - was[3]) / 2.0])
    };
    let mut by = d;
    for _ in 0..4 {
        let now = moved(p)?;
        if (0..2).all(|i| (now[i] - d[i]).abs() < 0.05) {
            return Ok(());
        }
        for i in 0..2 {
            by[i] = if now[i].abs() > 1e-6 && by[i] != 0.0 { by[i] * d[i] / now[i] } else { by[i] + d[i] - now[i] }
        }
        put(p, by)?
    }
    let name = p.seq(seq).and_then(|s| s.clip(id)).map(|c| c.name.clone()).unwrap_or_default();
    bail!("{} '{name}': its position follows a formula that does not let it be moved there: change the formula, or take it away first", cid(id))
}
pub(super) fn run(app: &App, a: &Args, seq: &Sequence) -> Result<Out> {
    let op = a.op();
    let p = app.project();
    let clips = a.need_clips("clips", app, seq)?;
    let at = a.time("at", app, seq)?.unwrap_or(app.playhead(seq));
    let t = seq.rate.snap_down(at);
    ensure!(a.get("at").is_none() || t <= seq.duration(), "{} is beyond the end of '{}' ({})", tc(seq, t), seq.name, tc(seq, seq.duration()));
    let reference = a.str("reference").unwrap_or(if op == "align_frame" { "frame" } else { "selection" }).to_string();
    let other = (reference.starts_with("clip:") || reference.parse::<u64>().is_ok()).then(|| a.clip("reference", app, seq)).transpose()?;
    ensure!(other.is_some() || ["frame", "safe", "selection"].contains(&reference.as_str()), "reference: {reference} is none of frame, safe, selection or a clip (clip:12)");
    ensure!(op == "align_frame" || other.is_none(), "distribute_frame: reference is selection, frame or safe; a clip is a reference of align_frame");
    // each clip at the moment, or the nearest one of it
    let when = |c: &Clip| t.clamp(c.start, (c.end() - Time(1)).max(c.start));
    let mut boxes: Vec<(Id, [f64; 4])> = vec![];
    for id in &clips {
        let (tr, _, c) = seq.find(*id).context("clip")?;
        ensure!(tr.kind == TrackKind::Video, "{} '{}' is sound: only pictures lie in the frame", cid(*id), c.name);
        if c.video.animated("position") {
            ensure!(c.contains(t), "the position of {} has keyframes: give at, a time inside of it ({} to {}), where it gets one", cid(*id), tc(seq, c.start), tc(seq, c.end()));
        }
        boxes.push((*id, seen(app, &p, seq, c, when(c))?));
    }
    let (fw, fh) = (seq.width.max(1) as f64, seq.height.max(1) as f64);
    let area = match reference.as_str() {
        "frame" => [0.0, 0.0, fw, fh],
        "safe" => {
            let s = titles::title_safe((fw / fh) as f32).map(f64::from);
            [s[0] * fw, s[1] * fh, s[2] * fw, s[3] * fh]
        }
        _ => match other {
            Some(o) => {
                let c = seq.clip(o).context("clip")?;
                let (tr, _, _) = seq.find(o).context("clip")?;
                ensure!(tr.kind == TrackKind::Video, "reference {} is sound: only pictures lie in the frame", cid(o));
                seen(app, &p, seq, c, when(c))?
            }
            None => {
                let moving = boxes.len();
                ensure!(moving >= if op == "align_frame" { 2 } else { 3 }, "{} clip(s) lie where they lie already in a box around themselves: name more, or reference=frame, safe or a clip", moving);
                boxes.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, (_, x)| [b[0].min(x[0]), b[1].min(x[1]), b[2].max(x[2]), b[3].max(x[3])])
            }
        },
    };
    // how far each moves
    let mut by: Vec<(Id, [f64; 2])> = vec![];
    if op == "align_frame" {
        let anchor = a.need("anchor")?;
        ensure!(ANCHORS.contains(&anchor), "anchor: {anchor} is none of {}", ANCHORS.join(", "));
        let (axis, goal) = on(&area, anchor);
        for (id, b) in &boxes {
            if Some(*id) == other {
                continue;
            }
            let mut d = [0.0; 2];
            d[axis] = goal - on(b, anchor).1;
            by.push((*id, d));
        }
    } else {
        let axis = match a.str("axis").unwrap_or("x") {
            "x" | "horizontal" => 0,
            "y" | "vertical" => 1,
            x => bail!("axis: {x} is neither x (across) nor y (up and down)"),
        };
        let anchor = a.str("anchor").unwrap_or("space");
        ensure!(SPACING.contains(&anchor), "anchor: {anchor} is none of {}", SPACING.join(", "));
        ensure!(anchor == "space" || on(&area, anchor).0 == axis, "anchor {anchor} lies on the other axis than axis={}", ["x", "y"][axis]);
        ensure!(boxes.len() >= 2, "distribute_frame needs two clips or more");
        // in the order in which their middles lie
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        let mid = |b: &[f64; 4]| (b[axis] + b[axis + 2]) / 2.0;
        order.sort_by(|i, j| mid(&boxes[*i].1).total_cmp(&mid(&boxes[*j].1)).then(i.cmp(j)));
        let (lo, hi) = (area[axis], area[axis + 2]);
        let size = |b: &[f64; 4]| b[axis + 2] - b[axis];
        let n = order.len();
        let mut starts = vec![0.0; n];
        if anchor == "space" {
            let total: f64 = order.iter().map(|i| size(&boxes[*i].1)).sum();
            let gap = (hi - lo - total) / (n - 1) as f64;
            let mut x = lo;
            for (k, i) in order.iter().enumerate() {
                starts[k] = x;
                x += size(&boxes[*i].1) + gap;
            }
        } else {
            // the outer ones touch the edges of what they are spread over, the anchors between them go in even steps
            let (first, last) = (&boxes[order[0]].1, &boxes[order[n - 1]].1);
            let offset = |b: &[f64; 4]| on(b, anchor).1 - b[axis];
            let (a0, a1) = (lo + offset(first), hi - size(last) + offset(last));
            for (k, i) in order.iter().enumerate() {
                starts[k] = a0 + (a1 - a0) * k as f64 / (n - 1) as f64 - offset(&boxes[*i].1);
            }
        }
        for (k, i) in order.iter().enumerate() {
            let mut d = [0.0; 2];
            d[axis] = starts[k] - boxes[*i].1[axis];
            by.push((boxes[*i].0, d));
        }
    }
    let label = if op == "align_frame" { "Align in the frame" } else { "Distribute in the frame" };
    let sc = schemas::clip_video();
    let (_, info) = app.mutate(a, label, |p| {
        for (id, d) in &by {
            if d[0].abs() < 1e-9 && d[1].abs() < 1e-9 {
                continue;
            }
            let c = p.clip_mut(seq.id, *id)?;
            let key = c.video.animated("position").then(|| c.local_time(t));
            let lt = key.unwrap_or(c.local_time(when(c)));
            let v = c.video.get(sc, cv::POSITION, lt);
            let linked = pn_model::links::linked(c);
            let mut put = |p: &mut Project, by: [f64; 2]| {
                let x = [(v[0] as f64 + by[0]) as f32, (v[1] as f64 + by[1]) as f32, v[2], v[3]];
                p.clip_mut(seq.id, *id)?.video.set(sc, "position", x, key).with_context(|| format!("{}: the position {:.1}, {:.1} px", cid(*id), x[0], x[1]))
            };
            put(p, *d)?;
            if linked {
                by_formula(app, p, seq.id, *id, t, &boxes, *d, &mut put)?
            }
        }
        Ok(())
    })?;
    let rows: Vec<Value> = by
        .iter()
        .map(|(id, d)| {
            let b = boxes.iter().find(|x| x.0 == *id).map_or([0.0; 4], |x| x.1);
            json!({"clip": cid(*id), "before": round(b), "box": round([b[0] + d[0], b[1] + d[1], b[2] + d[0], b[3] + d[1]]), "moved_px": [r3(d[0]), r3(d[1])]})
        })
        .collect();
    let mut o = json!({"clips": rows, "reference": other.map_or(reference.clone(), cid), "area": round(area), "at": tc(seq, t)});
    if let Some(i) = other {
        o["stays"] = json!(cid(i));
    }
    Ok(with(info, o).into())
}
