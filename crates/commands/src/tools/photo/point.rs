//! One colour by itself: it is picked in the photo, and what is like it gets another hue, saturation or light. It is a node with the key of that colour before the look of
//! the photo or of its set: it is found in every photo of the set, and the key goes on meaning the same whatever is done to the look.
use super::white::{Unit, units};
use super::*;
use crate::key_pick::{KeyColor, source};

/// The node of a colour, known by its label.
pub const POINT: &str = "Point colour";
pub fn is_point(n: &Node) -> bool {
    n.kind == NodeType::Corrector && n.label == POINT && n.windows.is_empty() && parts::ranged(n)
}
/// Stops that the luminance of 100 is.
const STOPS: f64 = 1.5;
/// Degrees that the hue of 100 is.
const TURN: f64 = 60.0;
/// What is like a colour, and what a range of 50 takes in beyond it: the width in hue (turns), and the shares of its saturation and of its luminance that are enough.
const HUE: [f32; 2] = [0.03, 0.035];
const PALE: [f32; 2] = [0.85, 0.3];
const DARK: [f32; 2] = [0.5, 0.2];

/// One colour of a photo as a person sees it: where it is (hue 0..1, saturation, light, as a key sees them), and what it gets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Colour {
    pub at: [f32; 3],
    pub hue: f64,
    pub saturation: f64,
    pub luminance: f64,
    /// How much is like it, 0 to 100.
    pub range: f64,
}
impl Colour {
    /// Hue, saturation and luminance that are taken in. A thing has its colour in the light and in the shade: its luminance says little, and how pale something may be goes by
    /// how pale the colour is that was picked. Up to the most colourful and to the lightest everything is; there the key has room for what was picked.
    fn key(&self) -> [(&'static str, [f32; 4]); 3] {
        let k = (self.range / 50.0) as f32;
        let from = |v: f32, share: f32| [(v * share).max(0.004), 1.0, (v * share * 0.4).max(0.004), v];
        [("qual_hue", [self.at[0], HUE[0] + HUE[1] * k, 0.012 + 0.03 * k, 0.0]), ("qual_sat", from(self.at[1], PALE[0] - PALE[1] * k)), ("qual_lum", from(self.at[2], DARK[0] - DARK[1] * k))]
    }
    pub fn of(n: &Node) -> Option<Colour> {
        if !is_point(n) {
            return None;
        }
        let s = schemas::node();
        let v = |k: &str| s.find(k).map_or([0.0; 4], |i| n.params.get(s, i, Time::ZERO));
        let (h, sat, lum) = (v("qual_hue"), v("qual_sat"), v("qual_lum"));
        let whole = |x: f32| ((x as f64) * 10.0).round() / 10.0;
        // (colours of before have a key with two sides)
        let before = |b: [f32; 4]| b[1] < 1.0 || (b[2] - b[3]).abs() < 1e-5;
        let (k, at) = if before(sat) || before(lum) {
            let k = ((sat[2] - 0.06) / 0.1).clamp(0.0, 2.0);
            let mid = |b: [f32; 4], near: f32| if b[0] > 0.0 { b[0] + near + 0.12 * k } else { b[1] - near - 0.24 * k };
            (k, [h[0], mid(sat, 0.06), mid(lum, 0.08)])
        } else {
            (((h[1] - HUE[0]) / HUE[1]).clamp(0.0, 2.0), [h[0], sat[3], lum[3]])
        };
        Some(Colour {
            at,
            hue: whole(v("hue")[0] / TURN as f32 * 100.0),
            saturation: whole(pn_model::spoken::table("node", "saturation").show32(v("saturation")[0])),
            luminance: whole(v("exposure")[0] / STOPS as f32 * 100.0),
            range: whole(k * 50.0),
        })
    }
    /// About what it looks like, codes of a display.
    pub fn rgb(&self) -> [f32; 3] {
        let [h, s, l] = self.at;
        let c: [f32; 3] = std::array::from_fn(|i| {
            let x = (h * 6.0 + [0.0, 4.0, 2.0][i]).rem_euclid(6.0);
            1.0 - s.clamp(0.0, 1.0) * (1.0 - ((x - 3.0).abs() - 1.0).clamp(0.0, 1.0))
        });
        let k = l / crate::key_pick::luma(c).max(1e-3);
        c.map(|v| (v * k).clamp(0.0, 1.0))
    }
    /// The same place in the colours: what several photos have of it changes together.
    fn same(&self, o: &Colour) -> bool {
        self.at.iter().zip(o.at).all(|(a, b)| (a - b).abs() < 2e-3)
    }
    fn put(&self, n: &mut Node) -> Result<()> {
        let sc = schemas::node();
        for (k, v) in self.key() {
            n.params.set(sc, k, v, None)?
        }
        n.params.set_f(sc, "qual_mode", 0.0)?;
        n.params.set_f(sc, "qual_on", 1.0)?;
        n.params.set_f(sc, "hue", (self.hue / 100.0 * TURN) as f32)?;
        n.params.set_f(sc, "saturation", pn_model::spoken::table("node", "saturation").keep(self.saturation) as f32)?;
        n.params.set_f(sc, "exposure", (self.luminance / 100.0 * STOPS) as f32)
    }
}
/// The colours of a photo: those of its set, then its own, each with its owner (group or clip).
pub fn of_photo<'a>(p: &'a Project, c: &'a Clip) -> Vec<(Id, &'a Node, Colour)> {
    let set = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
    let of = |owner: Id, g: &'a Grade| g.nodes.iter().filter_map(move |n| Some((owner, n, Colour::of(n)?)));
    set.into_iter().flat_map(|g| g.post.iter().flat_map(move |x| of(g.id, x))).chain(c.grade.iter().flat_map(|g| of(c.id, g))).collect()
}
pub(super) fn told(p: &Project, c: &Clip) -> Vec<Value> {
    let f = |v: f32| round(v as f64, 3);
    of_photo(p, c).iter().map(|(k, n, x)| json!({"node": format!("node:{k}/{}", n.id), "colour": x.at.map(f), "hue": x.hue, "saturation": x.saturation, "luminance": x.luminance, "range": x.range, "off": !n.enabled})).collect()
}
fn owner(u: &Unit) -> Id {
    if u.group != 0 { u.group } else { u.photos[0].1.id }
}
/// The node of a new colour, of a set or of a photo: behind what the photo began with, before its look.
pub(super) fn add(p: &mut Project, album: Id, clip: Id, group: Id) -> Result<Id> {
    if group != 0 {
        sets::shared(p, group)?;
        return ed::add_node_in(p, album, group, ed::GraphOf::After, NodeType::Corrector, 0, false, false);
    }
    ed::mutate_grade(p, album, clip, |_| Ok(()))?;
    let g = p.seq(album).and_then(|s| s.clip(clip)).and_then(|c| c.grade.clone()).context("no grade")?;
    let of = |l: &str| g.nodes.iter().find(|n| n.label == l).map(|n| n.id);
    ed::add_node(p, album, clip, NodeType::Corrector, of(sets::START).or(of(sets::EVEN)).unwrap_or(0), false, false)
}
fn add_to(p: &mut Project, u: &Unit) -> Result<Id> {
    add(p, u.photos[0].0.id, u.photos[0].1.id, u.group)
}
/// The colour of a place of what is seen of a photo, as it reaches the node.
fn picked(app: &App, p: &ProjectRef, u: &Unit, node: Id, xy: [f64; 2]) -> Result<[f32; 3]> {
    let (s, c) = &u.photos[0];
    let s = p.seq(s.id).context("album")?.clone();
    let m = p.media.get(&c.media).context("media")?;
    let [x, y, w, h] = part(&s, c, m);
    let at = |v: f64, a: f32, n: f32| a + (v.clamp(0.0, 0.9999) as f32) * n;
    let src = source(&app.engine, p, &s, owner(u), node, moment(&s, c))?;
    let k: KeyColor = src.key(src.mean(at(xy[0], x, w), at(xy[1], y, h), 2));
    ensure!(k.s > 0.04, "that place has no colour: a mask by luminance finds greys");
    Ok([k.h, k.s, k.l])
}
/// `photo op=point`: xy (a place of the photo), hue, saturation, luminance, range; node: one that is there, which is changed, switched off or goes.
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let p0 = app.begun();
    let list = photos(&p0, a)?;
    let all = units(&p0, &list, a.bool("alone") == Some(true));
    let first = all.first().context("there is no photo in it")?;
    let number = |k: &str, lo: f64| -> Result<Option<f64>> {
        let v = a.f64(k);
        ensure!(v.is_none_or(|v| (lo..=100.0).contains(&v)), "{k} {} is outside of {lo}..100", v.unwrap_or(0.0));
        Ok(v)
    };
    let (hue, sat, lum, range) = (number("hue", -100.0)?, number("saturation", -100.0)?, number("luminance", -100.0)?, number("range", 0.0)?);
    let xy: Vec<f64> = a.list("xy").iter().filter_map(Value::as_f64).collect();
    ensure!(a.get("xy").is_none() && a.get("node").is_some() || xy.len() == 2 && xy.iter().all(|v| (0.0..=1.0).contains(v)), "xy: the place of the colour, [x, y] from 0 to 1 of what is seen of the photo");
    let change = |c: &mut Colour| {
        for (to, v) in [(&mut c.hue, hue), (&mut c.saturation, sat), (&mut c.luminance, lum), (&mut c.range, range)] {
            *to = v.unwrap_or(*to)
        }
    };
    let Some(addr) = a.str("node") else {
        let mut p = Project::clone(&p0);
        let n = add_to(&mut p, first)?;
        let mut c = Colour { at: picked(app, &std::sync::Arc::new(p), first, n, [xy[0], xy[1]])?, range: 50.0, ..Default::default() };
        change(&mut c);
        let (made, info) = app.mutate(a, "Point colour", |p| {
            all.iter()
                .map(|u| {
                    let n = add_to(p, u)?;
                    ed::mutate_graph(p, u.photos[0].0.id, owner(u), n, |g| {
                        let n = crate::there::node(g, n)?;
                        n.label = POINT.into();
                        c.put(n)
                    })?;
                    Ok((owner(u), n))
                })
                .collect::<Result<Vec<_>>>()
        })?;
        let (k, n) = made[0];
        return Ok(with(info, json!({"node": format!("node:{k}/{n}"), "photos": photos_of(&all), "colour": c.at.map(|v| round(v as f64, 3))})).into());
    };
    let wrong = || format!("node: '{addr}' is no colour of these photos; photo(op=get) tells them");
    let (k, n) = addr.strip_prefix("node:").and_then(|t| t.split_once('/')).and_then(|(k, n)| Some((k.parse::<Id>().ok()?, n.parse::<Id>().ok()?))).with_context(wrong)?;
    // of several photos each has the colour by itself
    let has = |owner: Id, c: &Clip| -> Vec<(Id, Colour)> { of_photo(&p0, c).into_iter().filter(|x| x.0 == owner).map(|x| (x.1.id, x.2)).collect() };
    let known = all.iter().flat_map(|u| &u.photos).chain(&list).find_map(|x| has(k, &x.1).into_iter().find(|x| x.0 == n)).with_context(wrong)?.1;
    let mut to = known;
    if let [x, y] = xy[..] {
        let u = Unit { photos: first.photos.clone(), group: if p0.groups.iter().any(|g| g.id == k) { k } else { 0 } };
        to.at = picked(app, &p0, &u, n, [x, y])?
    }
    change(&mut to);
    let mut mine = vec![(first.photos[0].0.id, k, n)];
    for u in all.iter().filter(|u| owner(u) != k) {
        mine.extend(has(owner(u), &u.photos[0].1).into_iter().filter(|x| x.1.same(&known)).map(|x| (u.photos[0].0.id, owner(u), x.0)))
    }
    let gone = a.bool("remove_it") == Some(true);
    let (_, info) = app.mutate(a, if gone { "Remove point colour" } else { "Point colour" }, |p| {
        for (s, k, n) in &mine {
            if gone {
                ed::remove_node(p, *s, *k, *n)?;
                continue;
            }
            ed::mutate_graph(p, *s, *k, *n, |g| {
                let n = crate::there::node(g, *n)?;
                if let Some(off) = a.bool("off") {
                    n.enabled = !off
                }
                to.put(n)
            })?
        }
        Ok(())
    })?;
    Ok(with(info, json!({"node": addr, "photos": photos_of(&all), "colour": to.at.map(|v| round(v as f64, 3)), "hue": to.hue, "saturation": to.saturation, "luminance": to.luminance, "range": to.range})).into())
}
fn photos_of(all: &[Unit]) -> Vec<String> {
    all.iter().flat_map(|u| &u.photos).map(|x| cid(x.1.id)).collect()
}
