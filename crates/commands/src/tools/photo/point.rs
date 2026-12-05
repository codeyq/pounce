//! One colour by itself: it is picked in the photo, and what is like it gets another hue, saturation or light. It is a node with the key of that colour after the look of
//! the photo or of its set, so that it is found in every photo of the set, and can be opened on the Color page.
use super::white::{Seen, units};
use super::*;
use crate::key_pick::{KeyColor, Ranges, key_color};

/// The node of a colour, known by its label.
pub const POINT: &str = "Point colour";
pub fn is_point(n: &Node) -> bool {
    n.kind == NodeType::Corrector && n.label == POINT && n.windows.is_empty() && parts::ranged(n)
}
/// `photo op=point`: xy (a place of the photo), hue, saturation, luminance, range.
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let p0 = app.begun();
    let list = photos(&p0, a)?;
    let u = units(&p0, &list, a.bool("alone") == Some(true)).into_iter().next().context("there is no photo in it")?;
    let xy: Vec<f64> = a.list("xy").iter().filter_map(Value::as_f64).collect();
    ensure!(xy.len() == 2 && xy.iter().all(|v| (0.0..=1.0).contains(v)), "xy: the place of the colour, [x, y] from 0 to 1 of what is seen of the photo");
    let number = |k: &str, lo: f64, hi: f64, or: f64| -> Result<f64> {
        let v = a.f64(k).unwrap_or(or);
        ensure!((lo..=hi).contains(&v), "{k} {v} is outside of {lo}..{hi}");
        Ok(v)
    };
    let (hue, sat, lum, range) = (number("hue", -100.0, 100.0, 0.0)?, number("saturation", -100.0, 100.0, 0.0)?, number("luminance", -100.0, 100.0, 0.0)?, number("range", 0.0, 100.0, 50.0)?);
    let s = Seen::of(app, &p0, &u, None)?;
    let to = s.space.gamut.to(pn_color::Gamut::Rec709);
    let (cx, cy) = ((xy[0] * s.w as f64) as i64, (xy[1] * s.h as f64) as i64);
    let keys: Vec<KeyColor> = (-2..=2i64)
        .flat_map(|y| (-2..=2i64).map(move |x| (x, y)))
        .map(|(x, y)| s.px[((cy + y).clamp(0, s.h as i64 - 1) * s.w as i64 + (cx + x).clamp(0, s.w as i64 - 1)) as usize])
        .map(|c| key_color(s.space, &to, c))
        .collect();
    let grey = keys.iter().map(|k| k.s).sum::<f32>() / keys.len() as f32;
    ensure!(grey > 0.04, "that place has no colour: a mask by luminance finds greys");
    // of 50 it is as wide as an eyedropper makes it, to all colours that are next to it at 100
    let k = (range / 50.0) as f32;
    let mut r = Ranges::of(|id| schemas::node().def(id).map_or([0.0; 4], |d| d.def)).replace(&keys);
    r.mode = 0;
    r.hue[1] = (r.hue[1] * k + 0.02).min(0.4);
    r.hue[2] = (0.05 * k).max(0.01);
    for b in [&mut r.sat, &mut r.lum] {
        let wide = 0.12 * k;
        (b[0], b[1], b[2], b[3]) = ((b[0] - wide).max(0.0), (b[1] + 2.0 * wide).min(1.0), 0.06 + 0.1 * k, 0.06 + 0.1 * k)
    }
    let (album, clip) = (u.photos[0].0.id, u.photos[0].1.id);
    let owner = if u.group != 0 { u.group } else { clip };
    let (node, info) = app.mutate(a, "Point colour", |p| {
        let after = if u.group != 0 {
            sets::shared(p, u.group)?
        } else {
            ed::mutate_grade(p, album, clip, |_| Ok(()))?;
            p.seq(album).and_then(|s| s.clip(clip)).and_then(|c| c.grade.as_ref()).map_or(0, |g| g.output)
        };
        let n = ed::add_node(p, album, owner, NodeType::Corrector, after, false, false)?;
        ed::mutate_graph(p, album, owner, n, |g| {
            let n = crate::there::node(g, n)?;
            n.label = POINT.into();
            let sc = schemas::node();
            for (k, v) in r.json() {
                n.params.set_json(sc, &k, &v, None)?
            }
            n.params.set_f(sc, "qual_on", 1.0)?;
            n.params.set_f(sc, "hue", hue as f32 * 0.6)?;
            n.params.set_f(sc, "saturation", (1.0 + sat / 100.0) as f32)?;
            n.params.set_f(sc, "exposure", (lum / 100.0 * 1.5) as f32)
        })?;
        Ok(n)
    })?;
    Ok(with(info, json!({"node": format!("node:{owner}/{node}"), "photos": u.photos.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>(), "key": r.json()})).into())
}
