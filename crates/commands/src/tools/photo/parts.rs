//! Parts of a photograph that are developed by themselves: op=mask. A mask is a node that works where its windows and its range of colours are; every part is a
//! window, found in the picture (the sky, people, what is in front, parts of faces, how near things are) or laid over it (a gradient, an ellipse, a brush).
//!
//! In a set what is found is found in each of its photos, one person (and what is of one person) wherever they are there; gradients, ellipses and ranges of colour and light lie and work alike in all of them. What is painted is
//! of one photo: a new mask by a brush is its own, and strokes over a mask of the set are there in the photo that they were painted in.
use super::*;
use pn_vision::geom::{self, Mat3};
pub use pn_vision::geom::{apply, inverse};
use pn_vision::mask as vm;

/// What a part can be: its word, what is looked for, and that what is found is what it leaves out.
const FOUND: &[(&str, OutlineOf, bool)] = &[
    ("sky", OutlineOf::Sky, false),
    ("subject", OutlineOf::Objects, false),
    ("background", OutlineOf::Objects, true),
    ("people", OutlineOf::People, false),
    ("person", OutlineOf::EachPerson, false),
    ("near", OutlineOf::Depth, false),
    ("face_skin", OutlineOf::FaceSkin, false),
    ("skin", OutlineOf::Skin, false),
    ("eyes", OutlineOf::Eyes, false),
    ("brows", OutlineOf::Brows, false),
    ("lips", OutlineOf::Lips, false),
    ("teeth", OutlineOf::Teeth, false),
    ("hair", OutlineOf::Hair, false),
    ("clothes", OutlineOf::Clothes, false),
];
pub(super) const WHAT: &[&str] = &["sky", "subject", "background", "people", "person", "near", "face_skin", "skin", "eyes", "brows", "lips", "teeth", "hair", "clothes", "brush", "linear", "radial", "color", "light"];

/// A node that works on a part of the picture.
pub fn is_mask(n: &Node) -> bool {
    n.kind == NodeType::Corrector && (!n.windows.is_empty() || ranged(n)) && !point::is_point(n)
}
/// It works on a range of colours or light.
pub fn ranged(n: &Node) -> bool {
    n.params.b(schemas::node(), schemas::np::QUAL_ON, Time::ZERO)
}
/// What a window of a mask is, by the words of `photo op=mask`.
pub fn kind(w: &Window) -> &'static str {
    match (w.kind, w.outline.as_ref()) {
        (WindowType::Matte, None) => "brush",
        (WindowType::Matte, Some(o)) => FOUND.iter().find(|f| f.1 == o.of && f.2 == (w.invert && o.of == OutlineOf::Objects)).map_or("subject", |f| f.0),
        (WindowType::Gradient, _) => "linear",
        (WindowType::Circle, _) => "radial",
        _ => "shape",
    }
}
/// What a range of a mask is.
pub fn range_kind(n: &Node) -> &'static str {
    let s = schemas::node();
    let v = |k: &str| s.find(k).map_or([0.0; 4], |i| n.params.get(s, i, Time::ZERO));
    let all = v("qual_hue")[1] >= 0.998 && v("qual_sat")[..2] == [0.0, 1.0];
    if v("qual_mode")[0] as i32 == 2 || (v("qual_mode")[0] == 0.0 && all) { "light" } else { "color" }
}
/// From places of the frame of an album to places of the photo that lies there (0..1 of it, without its crop).
pub fn to_photo(s: &Sequence, c: &Clip, m: &MediaItem) -> Mat3 {
    let (pw, ph) = m.info.video.first().map_or((1.0, 1.0), |v| (v.width.max(1) as f64, v.height.max(1) as f64));
    pn_render::sizing::onto_picture(c, c.local_time(moment(s, c)), s, pw, ph)
}
pub(super) fn places(a: &Args) -> Result<Vec<[f64; 2]>> {
    a.list("points")
        .iter()
        .map(|p| {
            let v: Vec<f64> = p.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
            ensure!(v.len() == 2 && v.iter().all(|x| (-1.0..=2.0).contains(x)), "points: each is [x, y] in shares of the photo, got {p}");
            Ok([v[0], v[1]])
        })
        .collect()
}
/// Where a mask is, or will be: of which group or photo, and its photos.
struct Place {
    album: SequenceRef,
    owner: Id,
    photos: Vec<ClipRef>,
    /// The mask that is changed; 0: a new one.
    node: Id,
}
fn owners(app: &App, p: &Project, a: &Args, what: &str) -> Result<Vec<Place>> {
    if let Some(t) = a.str("mask") {
        let of = named(p, a)?.map_or_else(|| photos(p, a).ok().and_then(|v| v.first().map(|x| x.0.clone())), Some);
        let seq = match of {
            Some(s) => s,
            None => app.seq(a)?,
        };
        let place = |t: &str| {
            let params::Target::Node(owner, node) = params::resolve(app, &seq, t)? else { bail!("mask: '{t}' is no mask: node:<photo or group>/<node>, photo(op=get) tells them") };
            let in_it: Vec<ClipRef> = albums(p).filter(|s| s.id == seq.id).flat_map(|s| of_album(p, s)).filter(|c| c.id == owner || (c.group != 0 && c.group == owner)).collect();
            ensure!(!in_it.is_empty(), "mask: {t} is of no photo of '{}'", seq.name);
            Ok(Place { album: seq.clone(), owner, photos: in_it, node })
        };
        return std::iter::once(t.to_string()).chain(a.strings("also")).map(|t| place(&t)).collect();
    }
    let list = photos(p, a)?;
    ensure!(!list.is_empty(), "there is no photo in it");
    // what is painted is of one photo
    let alone = a.bool("alone") == Some(true) || what == "brush";
    let mut out: Vec<Place> = vec![];
    for (s, c) in list {
        if alone || c.group == 0 {
            out.push(Place { album: s, owner: c.id, photos: vec![c], node: 0 })
        } else if !out.iter().any(|x| x.owner == c.group) {
            let all: Vec<ClipRef> = of_album(p, &s).into_iter().filter(|x| x.group == c.group).collect();
            out.push(Place { album: s, owner: c.group, photos: all, node: 0 })
        }
    }
    Ok(out)
}
/// The part that is asked for, as a window; when it is drawn it lies on the photo. `o`: what is looked for.
fn window(a: &Args, what: &str, o: Option<&Outline>, invert: bool, m: &MediaItem, kept: &str) -> Result<Window> {
    let sc = schemas::window();
    let op = match a.str("join") {
        None | Some("add") => MaskOp::Add,
        Some("subtract") => MaskOp::Subtract,
        _ => MaskOp::Intersect,
    };
    let mut w = Window { op, invert: invert != a.bool("invert").unwrap_or(false), ..Default::default() };
    let soft = a.f64("soft");
    if let Some(s) = soft {
        ensure!((0.0..=1.0).contains(&s), "soft: 0 to 1")
    }
    if let Some(o) = o {
        (w.kind, w.outline) = (WindowType::Matte, Some(o.clone()));
        w.params.set(sc, "softness", [soft.unwrap_or(0.0) as f32; 4], None)?;
        return Ok(w);
    }
    let p = places(a)?;
    let aspect = m.info.video.first().map_or(1.0, |v| v.width.max(1) as f64 / v.height.max(1) as f64);
    match what {
        "brush" => {
            w.kind = WindowType::Matte;
            w.params.set(sc, "softness", [0.0; 4], None)?;
            w.paint.push(stroke(a, p, m, kept)?)
        }
        "linear" => {
            let l = match p[..] {
                [] => [[0.5, 0.25], [0.5, 0.6]],
                [a, b] => [a, b],
                _ => bail!("points: a gradient has two, where it is whole and where it ends"),
            };
            linear(&mut w, l, aspect)?
        }
        _ => {
            let (c, e) = match p[..] {
                [] => ([0.5, 0.5], [0.75, 0.75]),
                [a] => (a, [a[0] + 0.2, a[1] + 0.2]),
                [a, b] => (a, b),
                _ => bail!("points: an ellipse has its middle and a corner of the box around it"),
            };
            radial(&mut w, c, [(e[0] - c[0]).abs(), (e[1] - c[1]).abs()], soft.unwrap_or(0.5) as f32, aspect)?
        }
    }
    Ok(w)
}
/// A gradient over a photo: where it is whole and where it ends. `aspect`: width of the photo over its height.
pub(super) fn linear(w: &mut Window, [f, t]: [[f64; 2]; 2], aspect: f64) -> Result<()> {
    let sc = schemas::window();
    (w.kind, w.on_picture) = (WindowType::Gradient, aspect as f32);
    let d = [(t[0] - f[0]) * aspect, t[1] - f[1]];
    let long = d[0].hypot(d[1]);
    ensure!(long > 1e-4, "points: a gradient begins and ends at two places");
    w.params.set(sc, "center", [(f[0] + t[0]) as f32 * 0.5, (f[1] + t[1]) as f32 * 0.5, 0.0, 0.0], None)?;
    w.params.set_f(sc, "rotation", (-d[0]).atan2(d[1]).to_degrees() as f32)?;
    w.params.set(sc, "softness", [(long * 0.25) as f32; 4], None)
}
/// An ellipse over a photo: its middle, and half its width and height.
pub(super) fn radial(w: &mut Window, c: [f64; 2], size: [f64; 2], soft: f32, aspect: f64) -> Result<()> {
    let sc = schemas::window();
    (w.kind, w.on_picture) = (WindowType::Circle, aspect as f32);
    ensure!(size.iter().all(|x| *x > 1e-3), "points: the box around an ellipse has a width and a height");
    w.params.set(sc, "center", [c[0] as f32, c[1] as f32, 0.0, 0.0], None)?;
    w.params.set(sc, "size", [size[0] as f32, size[1] as f32, 0.0, 0.0], None)?;
    // (inwards: it ends where it was drawn)
    w.params.set(sc, "softness", [soft, 0.0, soft, 0.0], None)
}
/// A stroke of a brush over a photo.
fn stroke(a: &Args, p: Vec<[f64; 2]>, m: &MediaItem, kept: &str) -> Result<std::sync::Arc<MaskStroke>> {
    ensure!(!p.is_empty(), "points: the stroke, [x, y] each in shares of the photo");
    ensure!(p.len() <= MaskStroke::POINTS, "points: at most {} of one stroke", MaskStroke::POINTS);
    let r = a.f64("radius").unwrap_or(0.03);
    ensure!((0.0005..=1.0).contains(&r), "radius: 0.0005 to 1 heights of the photo");
    Ok(std::sync::Arc::new(MaskStroke { erase: a.bool("erase").unwrap_or(false), radius: r as f32, soft: a.f64("soft").unwrap_or(0.5) as f32, frame: 0, first: 0, last: i64::from(i32::MAX), media: m.id, press: super::super::comp::pressure(a, p.len())?, points: p.iter().map(|p| p.map(|v| v as f32)).collect(), kept: kept.into() }))
}
/// Colours or light that a mask is of: parameters of its node.
fn range(app: &App, p0: &Project, a: &Args, what: &str, x: &Place, node: Option<Id>) -> Result<serde_json::Map<String, Value>> {
    let mut v = serde_json::Map::new();
    v.insert("qual_on".into(), json!(true));
    v.insert("qual_invert".into(), json!((a.str("join") == Some("subtract")) != a.bool("invert").unwrap_or(false)));
    if what == "light" {
        let r: Vec<f64> = a.list("tones").iter().filter_map(Value::as_f64).collect();
        let r = if a.get("tones").is_none() { vec![0.5, 1.0] } else { r };
        ensure!(r.len() == 2 && r[0] < r[1] && r.iter().all(|x| (0.0..=1.0).contains(x)), "tones: [darkest, brightest] that it is of, 0 black to 1 white");
        let s = a.f64("soft").unwrap_or(0.2) * 0.5;
        v.insert("qual_mode".into(), json!(2));
        v.insert("qual_lum".into(), json!([r[0], r[1], s, s]));
        return Ok(v);
    }
    let at = places(a)?;
    ensure!(!at.is_empty(), "points: where the colour is seen in the photo, [x, y] in shares of it (several: all of these colours)");
    // what reaches the node: of a new one what comes out of the last
    let mut p = p0.clone();
    let node = match node {
        Some(n) => n,
        None => new_node(&mut p, x, "")?,
    };
    let p = std::sync::Arc::new(p);
    let s = p.seq(x.album.id).context("album")?.clone();
    let ids = a.strings("ids");
    // (the photo that was named, of a set)
    let c = x.photos.iter().find(|c| ids.contains(&cid(c.id)) || ids.contains(&format!("media:{}", c.media))).or(x.photos.first()).context("photo")?;
    let m = p.media.get(&c.media).context("media")?;
    let src = crate::key_pick::source(&app.engine, &p, &s, x.owner, node, moment(&s, c))?;
    let frame = geom::inverse(&to_photo(&s, c, m));
    let colours: Vec<crate::key_pick::KeyColor> = at.iter().map(|q| { let f = geom::apply(&frame, *q); src.key(src.mean(f[0].clamp(0.0, 1.0) as f32, f[1].clamp(0.0, 1.0) as f32, 2)) }).collect();
    let mut k = crate::key_pick::Ranges::of(|_| [0.0; 4]).picked(crate::key_pick::Pick::Replace, &colours);
    // a colour is one in the light and in the shade, and a little to both sides
    let wide = a.f64("soft").unwrap_or(0.5) as f32;
    (k.lum, k.sat) = ([(k.lum[0] - 0.3).max(0.0), (k.lum[1] + 0.3).min(1.0), 0.15, 0.15], [(k.sat[0] - 0.4 * wide).max(0.0), (k.sat[1] + 0.4 * wide).min(1.0), 0.1, 0.1]);
    k.hue[1] = (k.hue[1] + 0.06 * wide).min(1.0);
    k.hue[2] = 0.02 + 0.06 * wide;
    v.insert("qual_mode".into(), json!(0));
    v.extend(k.json());
    Ok(v)
}
/// A corrector behind everything that a photo, or a set after its photos, has.
fn new_node(p: &mut Project, x: &Place, label: &str) -> Result<Id> {
    let group = p.groups.iter().any(|g| g.id == x.owner);
    let of = if group {
        sets::shared(p, x.owner)?;
        ed::GraphOf::After
    } else {
        ed::mutate_grade(p, x.album.id, x.owner, |_| Ok(()))?;
        ed::GraphOf::Node(0)
    };
    let last = ed::graph_of(p, x.album.id, x.owner, of).map_or(0, |g| g.output);
    let n = ed::add_node_in(p, x.album.id, x.owner, of, NodeType::Corrector, last, false, false)?;
    ed::mutate_graph(p, x.album.id, x.owner, n, |g| {
        crate::there::node(g, n)?.label = label.into();
        Ok(())
    })?;
    Ok(n)
}
/// Where whoever is at a place of one photo is in all of these: the photos that they are in, and a place on them there.
fn who(c: &Ctx, p: &Project, all: &[&ClipRef], named: &Clip, q: [f32; 2]) -> Result<Vec<(Id, [f32; 2])>> {
    // (a second one of a photo shows the same picture)
    let mut media: Vec<Id> = vec![];
    for c in all {
        if !media.contains(&c.media) {
            media.push(c.media)
        }
    }
    let look = |i: usize| {
        let m = p.media.get(&media[i]).with_context(|| format!("media:{}", media[i]))?;
        vm::who::everybody(&vision::picture_of_photo(m, vm::PHOTO)?, (media[i] == named.media).then_some(q))
    };
    let (seen, here): (Vec<_>, Vec<_>) = all_of(c, media.len(), "looking for them in the set", &look)?.into_iter().unzip();
    let (i, k) = here.iter().enumerate().find_map(|(i, k)| Some((i, (*k)?))).context("nobody was recognised there; press on somebody")?;
    let ids = vm::who::same(&seen);
    let place = |(i, v): (usize, &Vec<usize>), id: usize| Some((media[i], seen[i][v.iter().position(|x| *x == id)?].at));
    Ok(ids.iter().enumerate().filter_map(|x| place(x, ids[i][k])).collect())
}
pub(super) fn mask(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let what = a.str("part").unwrap_or("");
    let p0 = app.begun();
    let list = owners(app, &p0, a, what)?;
    let node = Some(list[0].node).filter(|n| *n != 0);
    ensure!(WHAT.contains(&what) || (what.is_empty() && node.is_some()), "part: what of the photo is meant: {}", WHAT.join(", "));
    let number = |k: &str, hi: f64| -> Result<Option<f64>> {
        let v = a.f64(k);
        ensure!(v.is_none_or(|v| (0.0..=hi).contains(&v)), "{k}: 0 to {hi}");
        Ok(v)
    };
    let amount = number("amount", 200.0)?;
    // (a photo calls two of them by other names than a node)
    let own = |k: String| match &*k { "sharpening" => "sharpen".into(), "sharpening_radius" => "sharpen_radius".into(), _ => k };
    let values: serde_json::Map<String, Value> = a.get("values").and_then(Value::as_object).cloned().unwrap_or_default().into_iter().map(|(k, v)| (own(k), v)).collect();
    let schema = schemas::node();
    for k in values.keys() {
        ensure!(schema.def(k).is_some(), "values: a mask has no '{k}'. Did you mean {}?", nearest(k, schema.defs.iter().map(|d| d.id)).join(", "))
    }
    values.iter().try_for_each(|(k, x)| super::values::within(k, x))?;
    let found = FOUND.iter().find(|f| f.0 == what);
    let at = places(a)?;
    let outline = found.map(|f| {
        let one = matches!(f.0, "person" | "subject" | "background" | "face_skin" | "skin" | "eyes" | "brows" | "lips" | "teeth" | "hair" | "clothes");
        let mut o = if f.1 == OutlineOf::Depth { vm::depth() } else { vm::open(f.1, vm::PHOTO) };
        o.at = at.first().filter(|_| one).map(|p| p.map(|v| v as f32));
        o
    });
    ensure!(what != "person" || !at.is_empty(), "points: where the person is, [x, y] in shares of the photo (people: everybody)");
    let named = |x: &Place| { let ids = a.strings("ids"); x.photos.iter().find(|c| ids.contains(&cid(c.id)) || ids.contains(&format!("media:{}", c.media))).or(x.photos.first()).cloned() };
    // one person is the same one in all of these photos, wherever they are
    let of_one = outline.as_ref().and_then(|o| o.at).filter(|_| !matches!(what, "subject" | "background"));
    let every: Vec<&ClipRef> = list.iter().flat_map(|x| &x.photos).collect();
    let outline = match (outline, of_one.filter(|_| every.len() > 1)) {
        (Some(o), Some(q)) => Some(Outline { who: who(c, &p0, &every, &*named(&list[0]).context("photo")?, q)?, ..o }),
        (o, _) => o,
    };
    // looked for in every photo, before anything is changed
    let mut rows: Vec<Value> = vec![];
    let mut empty: Vec<Id> = vec![];
    if let Some(o) = &outline {
        let of = o.of;
        for x in &list {
            let ids: Vec<Id> = x.photos.iter().map(|c| c.id).collect();
            let covers = vision::masks_of_photos(app, c, &x.album, &ids, o)?;
            if covers.iter().all(|v| *v <= 0.0) {
                empty.push(x.owner)
            }
            rows.extend(ids.iter().zip(covers).map(|(c, v)| json!({"photo": cid(*c), "covers": round(v as f64, 4)})))
        }
        let none = rows.iter().all(|r| r["covers"].as_f64().unwrap_or(0.0) <= 0.0);
        ensure!(!none || of == OutlineOf::Depth, "{}", match what {
            "sky" => "no sky was found in it".to_string(),
            "people" | "person" => "nobody was recognised in it; subject finds things".to_string(),
            "subject" | "background" => "nothing stands out from the background in it".to_string(),
            "hair" => "no hair was found in it".to_string(),
            _ => "no face was found in it that is large enough".to_string(),
        })
    }
    // (of several photos those get one that have what it is of)
    let mut list = list;
    if node.is_none() && outline.as_ref().is_some_and(|o| o.of != OutlineOf::Depth) {
        list.retain(|x| !empty.contains(&x.owner))
    }
    let ranges = match what {
        "color" | "light" => {
            let has = node.and_then(|n| ed::graph_of(&p0, list[0].album.id, list[0].owner, n.into())?.node(n).cloned());
            ensure!(has.is_none() || a.str("join") != Some("add"), "join: a range of colour or light narrows a mask (intersect), or is taken out of it (subtract); another mask adds");
            // (the colour is that of the place in the first photo, whatever the others have there)
            vec![range(app, &p0, a, what, &list[0], node)?; list.len()]
        }
        _ => vec![],
    };
    // a stroke that keeps to edges: where they are in that photo
    let mut kept = vec![String::new(); list.len()];
    if what == "brush" && a.bool("to_edges") == Some(true) {
        let line: Vec<[f32; 2]> = at.iter().map(|p| p.map(|v| v as f32)).collect();
        for (x, k) in list.iter().zip(&mut kept) {
            let m = named(x).and_then(|c| p0.media.get(&c.media)).context("media")?;
            *k = vm::keep(&*repair::picture(m)?, &line, a.f64("radius").unwrap_or(0.03) as f32)
        }
    }
    let label = if node.is_some() { "Change mask" } else { "New mask" };
    let (made, info) = app.mutate(a, label, |p| {
        let mut made = vec![];
        for (i, x) in list.iter().enumerate() {
            let n = match x.node {
                0 => new_node(p, x, a.str("name").unwrap_or(""))?,
                n => n,
            };
            let w = match what {
                "" | "color" | "light" => None,
                _ => {
                    // (what is drawn is drawn over the first, and lies at the same place of the others; a stroke is over the photo itself)
                    let c = named(if what == "brush" { x } else { &list[0] }).context("photo")?;
                    let m = p.media.get(&c.media).cloned().context("media")?;
                    let id = p.new_id();
                    Some(Window { id, ..window(a, what, outline.as_ref(), found.is_some_and(|f| f.2), &m, &kept[i])? })
                }
            };
            let wid = w.as_ref().map(|w| w.id);
            let wid = ed::mutate_graph(p, x.album.id, x.owner, n, |g| {
                let y = crate::there::node(g, n)?;
                ensure!(y.kind == NodeType::Corrector, "mask: node {n} is no corrector");
                let mut at = wid;
                if let Some(w) = w {
                    // another stroke goes over the one before
                    let brush = y.windows.last_mut().filter(|l| what == "brush" && l.kind == WindowType::Matte && l.op == w.op && a.str("join").is_none());
                    match brush {
                        Some(l) => {
                            ensure!(l.paint.len() < MaskStroke::MOST, "there are {} strokes already", l.paint.len());
                            l.paint.extend(w.paint);
                            at = Some(l.id)
                        }
                        None => y.windows.push(w),
                    }
                }
                for (k, v) in ranges.get(i).into_iter().flatten().chain(&values) {
                    if values.contains_key(k) { super::values::set(y, k, v)? } else { y.params.set_json(schema, k, v, None)? }
                }
                if let Some(v) = amount {
                    y.params.set_f(schema, "mix", (v / 100.0) as f32)?
                }
                Ok(at)
            })?;
            made.push((x.owner, n, wid))
        }
        Ok(made)
    })?;
    app.engine.playback.invalidate();
    let masks: Vec<Value> = made.iter().zip(&list).map(|((o, n, w), x)| with(json!({"mask": format!("node:{o}/{n}"), "photos": x.photos.len()}), w.map_or(json!({}), |w| json!({"window": format!("window:{w}")})))).collect();
    let mut o = json!({"mask": masks.first().map(|m| m["mask"].clone()), "masks": masks});
    if !rows.is_empty() {
        o["found"] = json!(rows)
    }
    Ok(with(info, o).into())
}
// ------------------------------------------------------------------ the same mask of other photos
/// Somebody, by the photos that they are known to be in and a place on them there.
pub type Who = Vec<(Id, [f32; 2])>;
/// The nodes of a photo by itself, or of a set.
fn nodes_of(p: &Project, owner: Id) -> Vec<&Node> {
    match p.groups.iter().find(|g| g.id == owner) {
        Some(g) => g.pre.iter().chain(&g.post).flat_map(|g| &g.nodes).collect(),
        None => albums(p).find_map(|s| s.clip(owner)).and_then(|c| c.grade.as_ref()).map_or(vec![], |g| g.nodes.iter().collect()),
    }
}
/// Whom a mask is of, where it is of one.
fn whom(p: &Project, owner: Id, w: &Window) -> Option<Who> {
    let o = w.outline.as_ref().filter(|o| !matches!(o.of, OutlineOf::Objects | OutlineOf::Sky | OutlineOf::Depth))?;
    if !o.who.is_empty() {
        return Some(o.who.clone());
    }
    let here = albums(p).flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).find(|c| c.id == owner || c.group != 0 && c.group == owner)?;
    Some(vec![(here.media, o.at?)])
}
type Two = (Id, [u32; 2], Id, [u32; 2]);
/// Who was found to be the same, and who not.
static MET: Mutex<std::collections::BTreeMap<Two, bool>> = Mutex::new(std::collections::BTreeMap::new());
fn two(a: &(Id, [f32; 2]), b: &(Id, [f32; 2])) -> Two {
    let (a, b) = if (a.0, a.1.map(f32::to_bits)) <= (b.0, b.1.map(f32::to_bits)) { (a, b) } else { (b, a) };
    (a.0, a.1.map(f32::to_bits), b.0, b.1.map(f32::to_bits))
}
/// They are the same person. None: nobody looked yet.
fn same_person(a: &Who, b: &Who) -> Option<bool> {
    if a.iter().any(|x| b.contains(x)) {
        return Some(true);
    }
    MET.lock().get(&two(a.first()?, b.first()?)).copied()
}
/// A piece of a mask is of the same as another one: what is found is what is meant, what was drawn lies alike. None: it is of people whom nobody compared yet.
fn same_piece(p: &Project, (x, a): (Id, &Window), (y, b): (Id, &Window)) -> Option<bool> {
    if (a.kind, a.op, a.invert) != (b.kind, b.op, b.invert) || kind(a) != kind(b) {
        return Some(false);
    }
    if a.outline.is_some() {
        return match (whom(p, x, a), whom(p, y, b)) {
            (Some(a), Some(b)) => same_person(&a, &b),
            (a, b) => Some(a.is_none() && b.is_none()),
        };
    }
    let strokes = |w: &Window| w.paint.iter().map(|s| (s.erase, s.radius.to_bits(), s.soft.to_bits(), s.points.clone())).collect::<Vec<_>>();
    Some(a.params == b.params && a.points == b.points && strokes(a) == strokes(b))
}
fn alike(p: &Project, (x, a): (Id, &Node), (y, b): (Id, &Node)) -> Option<bool> {
    // (the sky is the sky, whatever was mended or taken out of it there)
    if let (Some(u), Some(v)) = (a.windows.first(), b.windows.first()) && (u.outline.is_some() || v.outline.is_some()) {
        return same_piece(p, (x, u), (y, v));
    }
    let s = schemas::node();
    let range = |n: &Node| s.defs.iter().enumerate().filter(|d| d.1.group == "qualifier").map(|d| n.params.get(s, d.0, Time::ZERO)).collect::<Vec<_>>();
    if a.windows.len() != b.windows.len() || ranged(a) != ranged(b) || ranged(a) && range(a) != range(b) {
        return Some(false);
    }
    a.windows.iter().zip(&b.windows).try_fold(true, |k, (u, v)| Some(k && same_piece(p, (x, u), (y, v))?))
}
/// The mask of another photo (or set) that is of the same: sky and sky, one person wherever they are, what was drawn where it is a copy. Of two that are alike the
/// first goes with the first.
pub fn same_in(p: &Project, owner: Id, node: Id, there: Id) -> Option<Id> {
    let mine = nodes_of(p, owner);
    let n = mine.iter().find(|n| n.id == node)?;
    let is = |k: Id, x: &&&Node| is_mask(x) && alike(p, (owner, n), (k, x)) == Some(true);
    let place = mine.iter().take_while(|x| x.id != node).filter(|x| is(owner, x)).count();
    nodes_of(p, there).iter().filter(|x| is(there, x)).nth(place).map(|n| n.id)
}
/// The piece of the mask `same_in` found that is of the same as one of this one.
pub fn same_piece_in(p: &Project, (owner, node, window): (Id, Id, Id), (there, other): (Id, Id)) -> Option<Id> {
    let (a, b) = (nodes_of(p, owner), nodes_of(p, there));
    let (a, b) = (a.iter().find(|n| n.id == node)?, b.iter().find(|n| n.id == other)?);
    let w = a.windows.iter().find(|w| w.id == window)?;
    let is = |k: Id, x: &&Window| same_piece(p, (owner, w), (k, x)) == Some(true);
    let place = a.windows.iter().take_while(|x| x.id != window).filter(|x| is(owner, x)).count();
    b.windows.iter().filter(|x| is(there, x)).nth(place).map(|w| w.id)
}
/// People of whom it is not known yet whether they are the same: of a mask, and of those of other photos.
pub fn strangers(p: &Project, owner: Id, node: Id, there: &[Id]) -> Vec<((Id, [f32; 2]), (Id, [f32; 2]))> {
    let first = |k: Id, n: &Node| Some((n.windows.first()?.outline.as_ref()?.of, whom(p, k, n.windows.first()?)?));
    let Some((of, me)) = nodes_of(p, owner).iter().find(|n| n.id == node).and_then(|n| first(owner, n)) else { return vec![] };
    let others = there.iter().flat_map(|k| nodes_of(p, *k).into_iter().filter(|n| is_mask(n)).filter_map(move |n| first(*k, n)));
    others.filter(|x| x.0 == of && same_person(&me, &x.1).is_none()).filter_map(|x| Some((*me.first()?, *x.1.first()?))).collect()
}
/// Finds out whether they are the same. (It looks at both photos: not while somebody waits.)
pub fn meet_two(p: &Project, a: (Id, [f32; 2]), b: (Id, [f32; 2])) -> Result<bool> {
    let look = |x: &(Id, [f32; 2])| vm::who::everybody(&vision::picture_of_photo(p.media.get(&x.0).context("media")?, vm::PHOTO)?, Some(x.1));
    let same = match (look(&a), look(&b)) {
        (Ok((u, Some(i))), Ok((v, Some(k)))) => { let ids = vm::who::same(&[u, v]); ids[0][i] == ids[1][k] }
        // (who cannot be seen is nobody's double)
        _ => false,
    };
    MET.lock().insert(two(&a, &b), same);
    Ok(same)
}
/// In which photos of a set the parts of a mask that are looked for were found. None: nothing is looked for, or it is of one photo.
pub fn found_in(p: &Project, owner: Id, node: Id) -> Option<Vec<(Id, bool)>> {
    static SEEN: Mutex<std::collections::BTreeMap<std::path::PathBuf, (std::time::SystemTime, bool)>> = Mutex::new(std::collections::BTreeMap::new());
    let g = p.groups.iter().find(|g| g.id == owner)?;
    let n = g.pre.iter().chain(&g.post).flat_map(|g| &g.nodes).find(|n| n.id == node)?;
    let outlines: Vec<&Outline> = n.windows.iter().filter(|w| w.op == MaskOp::Add && w.kind == WindowType::Matte).filter_map(|w| w.outline.as_ref()).filter(|o| o.of != OutlineOf::Depth).collect();
    if outlines.is_empty() {
        return None;
    }
    let there = |c: &Clip, o: &Outline| -> Option<bool> {
        let m = p.media.get(&c.media)?;
        let file = vm::file(m.pictured(), c.stream, &vm::piece(&*o.in_photo(m.id)?, 0));
        let at = std::fs::metadata(&file).and_then(|m| m.modified()).ok()?;
        if let Some((_, v)) = SEEN.lock().get(&file).filter(|x| x.0 == at) {
            return Some(*v);
        }
        let v = vm::MaskTrack::load(&file, m.pictured()).ok().and_then(|t| t.get(0)).is_some_and(|m| m.area() > 1e-4);
        SEEN.lock().insert(file, (at, v));
        Some(v)
    };
    let mut v: Vec<(Id, bool)> = albums(p).flat_map(|s| of_album(p, &s)).filter(|c| c.group == owner).map(|c| (c.id, outlines.iter().any(|o| there(&c, o) == Some(true)))).collect();
    v.dedup_by_key(|x| x.0);
    Some(v)
}
/// What masks look for is looked for in photos (album, clip) where that was not done: one that a mask was pasted onto, one that joined a set, one that was turned.
pub(in crate::tools) fn find(app: &App, c: &Ctx, list: &[(Id, Id)]) {
    if let Err(e) = meet(app, list) {
        crate::value::warn(format!("somebody whom a mask is of was not looked for: {e:#}"))
    }
    let p = app.project();
    let mut any = false;
    for (s, id) in list {
        let Some(s) = p.seq(*s).cloned() else { continue };
        let Some((x, m)) = s.clip(*id).and_then(|x| Some((x, p.media.get(&x.media)?))) else { continue };
        let set = p.groups.iter().find(|g| x.group != 0 && g.id == x.group);
        let all = x.grade.iter().chain(set.into_iter().flat_map(|g| g.pre.iter().chain(&g.post))).flat_map(|g| &g.nodes).flat_map(|n| &n.windows);
        // (what its effects go by: how near things are, and who the focus is on)
        let by = pn_render::mattes::wanted(&p, x).into_iter().map(std::borrow::Cow::Owned);
        for o in all.filter(|w| w.kind == WindowType::Matte && !w.disabled).filter_map(|w| w.outline.as_ref()?.in_photo(m.id)).chain(by) {
            if vm::file(m.pictured(), x.stream, &vm::piece(&o, 0)).is_file() {
                continue;
            }
            any = true;
            match vision::masks_of_photos(app, c, &s, &[*id], &o) {
                Err(e) => crate::value::warn(format!("a mask of '{}' covers nothing: {e:#}", x.name)),
                Ok(v) if o.of == OutlineOf::Objects && v.first().is_some_and(|a| *a <= 0.0) && blur::now(&p, x).amount > 0.0 => {
                    crate::value::warn(format!("nothing stands out in '{}': lens_blur_focus says what is sharp", x.name))
                }
                _ => {}
            }
        }
    }
    if any {
        app.engine.playback.invalidate()
    }
}
/// Somebody whom a mask is of is looked for in photos that came later: one that joined the set, one that the mask was pasted onto. Where they are goes into the step that
/// brought them together.
fn meet(app: &App, list: &[(Id, Id)]) -> Result<()> {
    type Who = Vec<(Id, [f32; 2])>;
    // (they are not in all of them: it is found out once)
    static NOT_THERE: Mutex<std::collections::BTreeSet<(u64, Vec<u32>)>> = Mutex::new(std::collections::BTreeSet::new());
    let (p, rev) = app.engine.doc.now();
    let mut seen: std::collections::HashMap<Id, Vec<vm::who::Somebody>> = Default::default();
    let mut found: Vec<(Who, Id, [f32; 2])> = vec![];
    for (s, id) in list {
        let Some((x, m)) = p.seq(*s).and_then(|s| s.clip(*id)).and_then(|x| Some((x, p.media.get(&x.media)?))) else { continue };
        let set = p.groups.iter().find(|g| x.group != 0 && g.id == x.group);
        let all = x.grade.iter().chain(set.into_iter().flat_map(|g| g.pre.iter().chain(&g.post))).flat_map(|g| &g.nodes).flat_map(|n| &n.windows);
        for o in all.filter_map(|w| w.outline.as_ref()).filter(|o| !o.who.is_empty() && o.in_photo(m.id).is_none()) {
            let key = (m.pictured(), o.who.iter().flat_map(|w| w.1.map(f32::to_bits)).collect::<Vec<u32>>());
            if m.offline || NOT_THERE.lock().contains(&key) || found.iter().any(|f| f.0 == o.who && f.1 == m.id) {
                continue;
            }
            // (those that they were in last)
            let known: Vec<(&std::sync::Arc<MediaItem>, [f32; 2])> = o.who.iter().rev().filter_map(|w| Some((p.media.get(&w.0).filter(|m| !m.offline)?, w.1))).take(3).collect();
            let mut look = |m: &std::sync::Arc<MediaItem>| -> Result<Vec<vm::who::Somebody>> {
                if let Some(v) = seen.get(&m.id) {
                    return Ok(v.clone());
                }
                let v = vm::who::everybody(&vision::picture_of_photo(m, vm::PHOTO)?, None)?.0;
                seen.insert(m.id, v.clone());
                Ok(v)
            };
            let mut set: Vec<Vec<vm::who::Somebody>> = known.iter().rev().map(|k| look(k.0)).collect::<Result<_>>()?;
            set.push(look(m)?);
            let ids = vm::who::same(&set);
            // who it is, said by the place on them that is known
            let near = |v: &[vm::who::Somebody], q: [f32; 2]| (0..v.len()).min_by(|a, b| { let d = |i: usize| (v[i].at[0] - q[0]).hypot(v[i].at[1] - q[1]); d(*a).total_cmp(&d(*b)) });
            let who = known.iter().rev().enumerate().find_map(|(i, k)| Some(ids[i][near(&set[i], k.1)?]));
            match ids.last().zip(who).and_then(|(v, w)| v.iter().position(|x| *x == w)) {
                Some(i) => found.push((o.who.clone(), m.id, set[set.len() - 1][i].at)),
                None => drop(NOT_THERE.lock().insert(key)),
            }
        }
    }
    if found.is_empty() {
        return Ok(());
    }
    app.engine.doc.amend(rev, |p| {
        let add = |g: &mut std::sync::Arc<Grade>| {
            let of = |o: &Outline| found.iter().filter(|f| f.0 == o.who).map(|f| (f.1, f.2)).collect::<Who>();
            if g.nodes.iter().flat_map(|n| &n.windows).filter_map(|w| w.outline.as_ref()).any(|o| !of(o).is_empty()) {
                for o in std::sync::Arc::make_mut(g).nodes.iter_mut().flat_map(|n| &mut n.windows).filter_map(|w| w.outline.as_mut()) {
                    let more = of(o);
                    o.who.extend(more)
                }
            }
        };
        p.groups.iter_mut().flat_map(|g| g.graphs_mut()).for_each(add);
        for (s, id) in list {
            p.clip_mut(*s, *id)?.grade.iter_mut().for_each(add)
        }
        Ok(())
    })?;
    Ok(())
}
/// The masks that a photo goes through: its own and those of its set.
pub(super) fn of_photo(p: &Project, c: &Clip) -> Vec<Value> {
    let group = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
    let own = c.grade.iter().map(|g| (c.id, g));
    own.chain(group.into_iter().flat_map(|x| x.pre.iter().chain(&x.post).map(move |g| (x.id, g))))
        .flat_map(|(o, g)| g.nodes.iter().filter(|n| is_mask(n)).map(move |n| (o, n)))
        .map(|(o, n)| {
            let parts: Vec<Value> = n
                .windows
                .iter()
                .map(|w| json!({"window": format!("window:{}", w.id), "part": kind(w), "join": w.op, "invert": w.invert}))
                .chain(ranged(n).then(|| json!({"part": range_kind(n), "join": if n.params.b(schemas::node(), schemas::np::QUAL_INVERT, Time::ZERO) { "subtract" } else { "intersect" }})))
                .collect();
            let found = found_in(p, o, n.id).map_or(json!({}), |v| {
                let not: Vec<String> = v.iter().filter(|x| !x.1).map(|x| cid(x.0)).collect();
                json!({"found_in": v.len() - not.len(), "not_in": not})
            });
            with(json!({"mask": format!("node:{o}/{}", n.id), "name": n.label, "of": if o == c.id { "photo" } else { "set" }, "on": n.enabled, "amount": round(n.params.f(schemas::node(), schemas::np::MIX, Time::ZERO) as f64 * 100.0, 1), "parts": parts}), found)
        })
        .collect()
}
