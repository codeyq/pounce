//! `fx` op=pip and op=collage: several pictures in one frame, placed to the pixel by the clips' own transform and crop, with edges from their own effects. What is
//! made can be changed like anything else: there is no layout behind it.
use super::everyday::fitted;
use super::*;
use pn_model::edit as ed;
use pn_model::{Interp, Keyframe};
use serde_json::Map;

/// A place in the frame, in timeline pixels.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Tile {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
const ANCHORS: [&str; 9] = ["top_left", "top", "top_right", "left", "center", "right", "bottom_left", "bottom", "bottom_right"];
const SHAPES: [&str; 6] = ["rectangle", "rounded", "ellipse", "polygon", "star", "heart"];
const ANIMS: [&str; 4] = ["none", "fade", "pop", "slide"];
const PIP: &str = "anchor width margin ratio shape radius border color shadow anim anim_dur";
const COLLAGE: &str = "layout spacing margin sync stagger shape radius border color shadow anim anim_dur";

/// What is asked for about the edges and the coming and going of a tile.
struct Look {
    shape: String,
    radius: f64,
    border: f64,
    color: Value,
    shadow: bool,
    anim: String,
    anim_dur: Time,
}
struct Given<'a>(&'a Map<String, Value>);
impl Given<'_> {
    fn num(&self, k: &str, dflt: f64, lo: f64, hi: f64) -> Result<f64> {
        let Some(v) = self.0.get(k) else { return Ok(dflt) };
        let x = v.as_f64().with_context(|| format!("values.{k}: expected a number, not {v}"))?;
        ensure!((lo..=hi).contains(&x), "values.{k}: {x} is out of range {lo} to {hi}");
        Ok(x)
    }
    fn one(&self, k: &str, of: &[&str], dflt: &str) -> Result<String> {
        let Some(v) = self.0.get(k) else { return Ok(dflt.into()) };
        let s = v.as_str().unwrap_or("");
        ensure!(of.contains(&s), "values.{k}: {v} is none of {}", of.join(", "));
        Ok(s.into())
    }
    fn on(&self, k: &str, dflt: bool) -> Result<bool> {
        let Some(v) = self.0.get(k) else { return Ok(dflt) };
        v.as_bool().with_context(|| format!("values.{k}: true or false, not {v}"))
    }
    fn look(&self) -> Result<Look> {
        Ok(Look {
            shape: self.one("shape", &SHAPES, "rectangle")?,
            radius: self.num("radius", 24.0, 0.0, 1000.0)?,
            border: self.num("border", 0.0, 0.0, 1000.0)?,
            color: self.0.get("color").cloned().unwrap_or(json!("#ffffff")),
            shadow: self.on("shadow", false)?,
            anim: self.one("anim", &ANIMS, "none")?,
            anim_dur: Time::from_secs(self.num("anim_dur", 0.4, 0.04, 10.0)?),
        })
    }
}
/// "2x2": columns and rows; none: as near to a square as the number of tiles allows.
fn grid(layout: Option<&Value>, n: usize) -> Result<(usize, usize)> {
    let auto = || {
        let c = (n as f64).sqrt().ceil() as usize;
        (c, n.div_ceil(c))
    };
    let Some(v) = layout else { return Ok(auto()) };
    let s = v.as_str().unwrap_or("");
    if s == "auto" {
        return Ok(auto());
    }
    let (c, r) = s.split_once('x').and_then(|(c, r)| Some((c.parse::<usize>().ok()?, r.parse::<usize>().ok()?))).with_context(|| format!("values.layout: {v} is not a grid; use \"2x2\" (columns x rows) or auto"))?;
    ensure!((1..=16).contains(&c) && (1..=16).contains(&r), "values.layout: {s} is out of range: 1 to 16 columns and rows");
    ensure!(c * r >= n, "values.layout: {s} has {} places, there are {n} clips", c * r);
    Ok((c, r))
}
/// The tiles of a grid, row by row. A last row that is not full is centred.
fn tiles(n: usize, (c, r): (usize, usize), frame: (f64, f64), margin: f64, gap: f64) -> Result<Vec<Tile>> {
    let (w, h) = ((frame.0 - 2.0 * margin - (c - 1) as f64 * gap) / c as f64, (frame.1 - 2.0 * margin - (r - 1) as f64 * gap) / r as f64);
    ensure!(w >= 1.0 && h >= 1.0, "values: with that spacing and margin nothing is left for the {c} x {r} tiles of a frame of {} x {}", frame.0, frame.1);
    Ok((0..n)
        .map(|i| {
            let (col, row) = (i % c, i / c);
            let here = if row == (n - 1) / c { n - row * c } else { c };
            let free = (c - here) as f64 * (w + gap) * 0.5;
            Tile { x: margin + free + col as f64 * (w + gap), y: margin + row as f64 * (h + gap), w, h }
        })
        .collect())
}
fn pip_tile(g: &Given, frame: (f64, f64), shape: f64) -> Result<Tile> {
    let w = g.num("width", 30.0, 1.0, 100.0)? / 100.0 * frame.0;
    let h = w / shape;
    let m = g.num("margin", 4.0, 0.0, 50.0)? / 100.0 * frame.1;
    let k = ANCHORS.iter().position(|a| *a == g.one("anchor", &ANCHORS, "bottom_right").unwrap_or_default()).with_context(|| format!("values.anchor is none of {}", ANCHORS.join(", ")))?;
    let along = |i: usize, all: f64, size: f64| [m, (all - size) * 0.5, all - m - size][i];
    Ok(Tile { x: along(k % 3, frame.0, w), y: along(k / 3, frame.1, h), w, h })
}
/// The picture of a clip fills its tile; what is over is cropped off evenly.
fn put(p: &mut Project, sid: Id, id: Id, t: Tile, frame: (f64, f64)) -> Result<()> {
    let s = p.seq(sid).context("no timeline")?;
    let c = s.clip(id).context("the clip is gone")?;
    let (fw, fh) = fitted(p, s, c, c.local_time(c.start));
    let k = (t.w / fw).max(t.h / fh);
    let (cx, cy) = ((fw - t.w / k) * 0.5, (fh - t.h / k) * 0.5);
    let sc = schemas::clip_video();
    let v = &mut p.clip_mut(sid, id)?.video;
    for x in ["anchor", "rotation", "pitch", "yaw", "crop_stays"] {
        v.reset(x)
    }
    for (x, y) in [("position", [t.x + t.w * 0.5 - frame.0 * 0.5, t.y + t.h * 0.5 - frame.1 * 0.5, 0.0, 0.0]), ("zoom", [k, k, 0.0, 0.0]), ("crop", [cx, cx, cy, cy])] {
        // keyframes of before would go on
        v.reset(x);
        v.set(sc, x, y.map(|q| q as f32), None)?
    }
    Ok(())
}
/// Its edges, as effects of its own. Those that an earlier arrangement made are replaced: they are the last ones of the stack, in this order.
fn edge(p: &mut Project, sid: Id, id: Id, t: Tile, frame: (f64, f64), l: &Look) -> Result<()> {
    let mut list: Vec<(&str, Map<String, Value>)> = vec![];
    let of = |v: Value| v.as_object().cloned().unwrap_or_default();
    if !matches!(l.shape.as_str(), "rectangle" | "rounded") {
        list.push(("shape_mask", of(json!({"shape": l.shape, "center": [(t.x + t.w * 0.5) / frame.0, (t.y + t.h * 0.5) / frame.1], "size": [t.w * 0.5 / frame.0, t.h * 0.5 / frame.1], "feather": 0}))))
    }
    let radius = if l.shape == "rounded" { l.radius } else { 0.0 };
    if l.border > 0.0 || radius > 0.0 {
        list.push(("border", of(json!({"width": l.border, "color": l.color, "position": "inside", "radius": radius, "opacity": if l.border > 0.0 { 100 } else { 0 }}))))
    }
    if l.shadow {
        list.push(("drop_shadow", Map::new()))
    }
    let made = p.clip_mut(sid, id)?;
    let keep = made.fx.iter().rposition(|e| !matches!(e.kind.as_str(), "shape_mask" | "border" | "drop_shadow")).map_or(0, |i| i + 1);
    let gone: Vec<String> = made.fx.drain(keep..).map(|e| e.kind).collect();
    if !gone.is_empty() {
        crate::value::warn(format!("{}: the edges it had are replaced ({})", cid(id), gone.join(", ")))
    }
    for (kind, vals) in list {
        let part = pn_engine::library::Part { base: kind.into(), values: vals, ..Default::default() };
        let e = super::library::effect_of(p, &part, false, Time::ZERO)?;
        p.clip_mut(sid, id)?.fx.push(e)
    }
    Ok(())
}
/// How it comes and goes.
fn animate(p: &mut Project, sid: Id, id: Id, t: Tile, frame: (f64, f64), l: &Look) -> Result<()> {
    let sc = schemas::clip_video();
    let c = p.clip_mut(sid, id)?;
    c.video.reset("opacity");
    if l.anim == "none" {
        return Ok(());
    }
    let (a, b) = (c.local_time(c.start), c.local_time(c.end()));
    let d = l.anim_dur.min((b - a) / 2);
    // quick at first, slow at its place; the other way round when it goes
    let zoom = c.video.value(sc, "zoom", a);
    let mut keys = |x: &str, v: [[f32; 2]; 4]| {
        let k = |t: Time, v: [f32; 2], ease: [f32; 4]| Keyframe { ease, ..Keyframe::vec(t, [v[0], v[1], 0.0, 0.0]).with(Interp::Bezier) };
        let hold = [0.0, 0.0, 1.0, 1.0];
        c.video.replace_keys(sc, x, vec![k(a, v[0], [0.16, 1.0, 0.3, 1.0]), k(a + d, v[1], hold), k(b - d, v[2], [0.7, 0.0, 0.84, 0.0]), k(b, v[3], hold)])
    };
    match l.anim.as_str() {
        "fade" => keys("opacity", [[0.0; 2], [100.0, 0.0], [100.0, 0.0], [0.0; 2]]),
        "pop" => {
            let z = [zoom[0], zoom[1]];
            keys("zoom", [[0.0; 2], z, z, [0.0; 2]])
        }
        _ => {
            // in from the nearest side, and out the same way
            let m = [t.x + t.w * 0.5 - frame.0 * 0.5, t.y + t.h * 0.5 - frame.1 * 0.5];
            let sides = [(t.x + t.w, [-1.0, 0.0]), (frame.0 - t.x, [1.0, 0.0]), (t.y + t.h, [0.0, -1.0]), (frame.1 - t.y, [0.0, 1.0])];
            let (far, dir) = sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).context("side")?;
            // (a shadow lies beside it)
            let far = far + if l.shadow { 0.08 * frame.1 } else { 0.0 };
            let out = [(m[0] + dir[0] * far) as f32, (m[1] + dir[1] * far) as f32];
            let at = m.map(|x| x as f32);
            keys("position", [out, at, at, out])
        }
    }
}
/// The clips play together: each on a track of its own from the same moment on, to the end of the shortest. Returns the moment.
fn together(p: &mut Project, sid: Id, ids: &[Id], stagger: Time) -> Result<Time> {
    let find = |p: &Project, id: Id| -> Result<(TrackKind, usize, Time, Time)> {
        let s = p.seq(sid).context("no timeline")?;
        let (t, _, c) = s.find(id).context("the clip is gone")?;
        let l = if t.kind == TrackKind::Audio { &s.audio } else { &s.video };
        Ok((t.kind, l.iter().position(|x| x.id == t.id).context("track")?, c.start, c.end()))
    };
    let at = ids.iter().map(|i| find(p, *i)).collect::<Result<Vec<_>>>()?.into_iter().map(|x| x.2).min().unwrap_or_default();
    // tracks that nothing lies on from there on, above those that are used
    let (mut nv, mut na) = p.seq(sid).map(|s| (s.video.len(), s.audio.len())).context("no timeline")?;
    let mut used = vec![];
    for id in ids {
        let (kind, track, start, _) = find(p, *id)?;
        ensure!(kind == TrackKind::Video, "{} is not a picture", cid(*id));
        let s = p.seq(sid).context("no timeline")?;
        let link = s.clip(*id).map_or(0, |c| c.link);
        let sound: Vec<Id> = if link == 0 { vec![] } else { s.audio.iter().flat_map(|t| &t.clips).filter(|c| c.link == link).map(|c| c.id).collect() };
        let stays = !used.contains(&track) && start == at;
        let to = if stays { track } else { nv };
        nv += !stays as usize;
        used.push(to);
        if to != track || start != at {
            ed::move_clips(p, sid, &[*id], at - start, to as i32 - track as i32, pn_model::edit::PlaceMode::Overwrite, false, false)?;
            for a in sound {
                let (_, track, start, _) = find(p, a)?;
                ed::move_clips(p, sid, &[a], at - start, na as i32 - track as i32, pn_model::edit::PlaceMode::Overwrite, false, false)?;
                na += 1
            }
        }
    }
    // tiles that come one after another still play together: what is not seen yet is cut off at the head
    for (n, id) in ids.iter().enumerate() {
        let d = Time(stagger.0 * n as i64);
        if d > Time::ZERO {
            let (_, _, a, b) = find(p, *id)?;
            ensure!(b - a > d, "values.stagger: {} is over before it comes in, {:.2} s after the first", cid(*id), d.secs());
            ed::trim(p, sid, *id, true, d, false, true)?;
        }
    }
    let end = ids.iter().map(|i| find(p, *i)).collect::<Result<Vec<_>>>()?.into_iter().map(|x| x.3).min().unwrap_or_default();
    for id in ids {
        let (_, _, _, b) = find(p, *id)?;
        if b > end {
            ed::trim(p, sid, *id, false, end - b, false, true)?;
        }
    }
    Ok(at)
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let clips = a.need_clips("clips", app, &seq)?;
    for i in &clips {
        let (t, _, c) = seq.find(*i).context("clip")?;
        ensure!(t.kind == TrackKind::Video, "{} '{}' is not a picture", cid(*i), c.name);
    }
    let none = Map::new();
    let g = Given(a.get("values").and_then(Value::as_object).unwrap_or(&none));
    let collage = a.op() == "collage";
    let known = if collage { COLLAGE } else { PIP };
    if let Some(k) = g.0.keys().find(|k| !known.split(' ').any(|x| x == *k)) {
        bail!("values.{k}: op={} takes {}", a.op(), known.replace(' ', ", "))
    }
    let look = g.look()?;
    let frame = (seq.width.max(1) as f64, seq.height.max(1) as f64);
    // lengths are those of 1080 lines, like those of effects
    let px = frame.1 / 1080.0;
    let (places, stagger) = if collage {
        ensure!(clips.len() > 1, "a collage is of two clips or more; one picture over another is op=pip");
        let t = tiles(clips.len(), grid(g.0.get("layout"), clips.len())?, frame, g.num("margin", 0.0, 0.0, 500.0)? * px, g.num("spacing", 12.0, 0.0, 500.0)? * px)?;
        (t, seq.rate.snap_down(Time::from_secs(g.num("stagger", 0.0, 0.0, 60.0)?)))
    } else {
        let p = app.project();
        let one = |i: &Id| -> Result<Tile> {
            let c = seq.clip(*i).context("clip")?;
            let (w, h) = fitted(&p, &seq, c, c.local_time(c.start));
            let shape = match g.0.get("ratio").and_then(Value::as_str) {
                Some(r) => super::everyday::ratio(r)?,
                None if g.0.contains_key("ratio") => bail!("values.ratio: a shape like \"16:9\" or \"1:1\""),
                None => w / h,
            };
            pip_tile(&g, frame, shape)
        };
        (clips.iter().map(one).collect::<Result<Vec<_>>>()?, Time::ZERO)
    };
    let sync = collage && g.on("sync", true)?;
    ensure!(sync || stagger == Time::ZERO, "values.stagger: tiles come one after another when they play together (sync)");
    let (at, info) = app.mutate(a, if collage { "Collage" } else { "Picture in picture" }, |p| {
        let at = if sync { Some(together(p, seq.id, &clips, stagger)?) } else { None };
        for (id, t) in clips.iter().zip(&places) {
            put(p, seq.id, *id, *t, frame)?;
            edge(p, seq.id, *id, *t, frame, &look)?;
            animate(p, seq.id, *id, *t, frame, &look)?
        }
        Ok(at)
    })?;
    let round = |x: f64| (x * 1000.0).round() / 1000.0;
    let rows: Vec<Value> = clips.iter().zip(&places).map(|(i, t)| json!({"clip": cid(*i), "rect": [round(t.x), round(t.y), round(t.w), round(t.h)]})).collect();
    let mut o = json!({"tiles": rows});
    if let Some(t) = at {
        o["at"] = time_json(&seq, t)
    }
    Ok(with(info, o).into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grids() {
        assert_eq!((grid(None, 2).unwrap(), grid(None, 4).unwrap(), grid(None, 5).unwrap()), ((2, 1), (2, 2), (3, 2)));
        assert_eq!(grid(Some(&json!("1x3")), 3).unwrap(), (1, 3));
        assert!(grid(Some(&json!("1x2")), 3).is_err() && grid(Some(&json!("wide")), 3).is_err() && grid(Some(&json!("0x3")), 1).is_err());
        let t = tiles(5, (3, 2), (1920.0, 1080.0), 30.0, 12.0).unwrap();
        assert_eq!(t[0], Tile { x: 30.0, y: 30.0, w: 612.0, h: 504.0 });
        assert_eq!((t[2].x + t[2].w, t[4].y + t[4].h), (1890.0, 1050.0));
        // two in the last row: in its middle
        assert_eq!((t[3].x - 0.0, 1920.0 - t[4].x - t[4].w), (30.0 + 312.0, 342.0));
        assert!(tiles(4, (2, 2), (100.0, 100.0), 60.0, 0.0).is_err());
    }
}
