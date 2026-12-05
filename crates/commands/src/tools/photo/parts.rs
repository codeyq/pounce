//! Parts of a photograph that are developed by themselves: op=mask. A mask is a node that works where its windows and its range of colours are; every part is a
//! window, found in the picture (the sky, people, what is in front, parts of faces, how near things are) or laid over it (a gradient, an ellipse, a brush).
//!
//! In a set what is found is found in each of its photos; gradients, ellipses and ranges of colour and light lie and work alike in all of them. What is painted is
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
    ("eyes", OutlineOf::Eyes, false),
    ("brows", OutlineOf::Brows, false),
    ("lips", OutlineOf::Lips, false),
    ("teeth", OutlineOf::Teeth, false),
];
pub(super) const WHAT: &[&str] = &["sky", "subject", "background", "people", "person", "near", "face_skin", "eyes", "brows", "lips", "teeth", "brush", "linear", "radial", "color", "light"];

/// A node that works on a part of the picture.
pub fn is_mask(n: &Node) -> bool {
    n.kind == NodeType::Corrector && (!n.windows.is_empty() || ranged(n))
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
}
fn owners(app: &App, p: &Project, a: &Args, what: &str) -> Result<(Vec<Place>, Option<Id>)> {
    if let Some(t) = a.str("mask") {
        let of = named(p, a)?.map_or_else(|| photos(p, a).ok().and_then(|v| v.first().map(|x| x.0.clone())), Some);
        let seq = match of {
            Some(s) => s,
            None => app.seq(a)?,
        };
        let params::Target::Node(owner, node) = params::resolve(app, &seq, t)? else { bail!("mask: '{t}' is no mask: node:<photo or group>/<node>, photo(op=get) tells them") };
        let in_it: Vec<ClipRef> = albums(p).filter(|s| s.id == seq.id).flat_map(|s| of_album(p, s)).filter(|c| c.id == owner || (c.group != 0 && c.group == owner)).collect();
        ensure!(!in_it.is_empty(), "mask: {t} is of no photo of '{}'", seq.name);
        return Ok((vec![Place { album: seq, owner, photos: in_it }], Some(node)));
    }
    let list = photos(p, a)?;
    ensure!(!list.is_empty(), "there is no photo in it");
    // what is painted is of one photo
    let alone = a.bool("alone") == Some(true) || what == "brush";
    let mut out: Vec<Place> = vec![];
    for (s, c) in list {
        if alone || c.group == 0 {
            out.push(Place { album: s, owner: c.id, photos: vec![c] })
        } else if !out.iter().any(|x| x.owner == c.group) {
            let all: Vec<ClipRef> = of_album(p, &s).into_iter().filter(|x| x.group == c.group).collect();
            out.push(Place { album: s, owner: c.group, photos: all })
        }
    }
    Ok((out, None))
}
/// The part that is asked for, as a window; when it is drawn it lies on the photo. `o`: what is looked for.
fn window(a: &Args, what: &str, o: Option<&Outline>, invert: bool, m: &MediaItem) -> Result<Window> {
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
            w.paint.push(stroke(a, p, m)?)
        }
        "linear" => {
            (w.kind, w.on_picture) = (WindowType::Gradient, aspect as f32);
            let (f, t) = match p[..] {
                [] => ([0.5, 0.25], [0.5, 0.6]),
                [a, b] => (a, b),
                _ => bail!("points: a gradient has two, where it is whole and where it ends"),
            };
            let d = [(t[0] - f[0]) * aspect, t[1] - f[1]];
            let long = d[0].hypot(d[1]);
            ensure!(long > 1e-4, "points: a gradient begins and ends at two places");
            w.params.set(sc, "center", [(f[0] + t[0]) as f32 * 0.5, (f[1] + t[1]) as f32 * 0.5, 0.0, 0.0], None)?;
            w.params.set_f(sc, "rotation", (-d[0]).atan2(d[1]).to_degrees() as f32)?;
            w.params.set(sc, "softness", [(long * 0.25) as f32; 4], None)?
        }
        _ => {
            (w.kind, w.on_picture) = (WindowType::Circle, aspect as f32);
            let (c, e) = match p[..] {
                [] => ([0.5, 0.5], [0.75, 0.75]),
                [a] => (a, [a[0] + 0.2, a[1] + 0.2]),
                [a, b] => (a, b),
                _ => bail!("points: an ellipse has its middle and a corner of the box around it"),
            };
            let size = [(e[0] - c[0]).abs(), (e[1] - c[1]).abs()];
            ensure!(size.iter().all(|x| *x > 1e-3), "points: the box around an ellipse has a width and a height");
            let soft = soft.unwrap_or(0.5) as f32;
            w.params.set(sc, "center", [c[0] as f32, c[1] as f32, 0.0, 0.0], None)?;
            w.params.set(sc, "size", [size[0] as f32, size[1] as f32, 0.0, 0.0], None)?;
            // (inwards: it ends where it was drawn)
            w.params.set(sc, "softness", [soft, 0.0, soft, 0.0], None)?
        }
    }
    Ok(w)
}
/// A stroke of a brush over a photo.
pub(super) fn stroke(a: &Args, p: Vec<[f64; 2]>, m: &MediaItem) -> Result<std::sync::Arc<MaskStroke>> {
    ensure!(!p.is_empty(), "points: the stroke, [x, y] each in shares of the photo");
    ensure!(p.len() <= MaskStroke::POINTS, "points: at most {} of one stroke", MaskStroke::POINTS);
    let r = a.f64("radius").unwrap_or(0.03);
    ensure!((0.0005..=1.0).contains(&r), "radius: 0.0005 to 1 heights of the photo");
    Ok(std::sync::Arc::new(MaskStroke { erase: a.bool("erase").unwrap_or(false), radius: r as f32, soft: a.f64("soft").unwrap_or(0.5) as f32, frame: 0, first: 0, last: i64::from(i32::MAX), media: m.id, points: p.iter().map(|p| p.map(|v| v as f32)).collect() }))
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
pub(super) fn mask(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let what = a.str("part").unwrap_or("");
    let p0 = app.begun();
    let (list, node) = owners(app, &p0, a, what)?;
    ensure!(WHAT.contains(&what) || (what.is_empty() && node.is_some()), "part: what of the photo is meant: {}", WHAT.join(", "));
    let number = |k: &str, hi: f64| -> Result<Option<f64>> {
        let v = a.f64(k);
        ensure!(v.is_none_or(|v| (0.0..=hi).contains(&v)), "{k}: 0 to {hi}");
        Ok(v)
    };
    let amount = number("amount", 100.0)?;
    let values = a.get("values").and_then(Value::as_object).cloned().unwrap_or_default();
    let schema = schemas::node();
    for k in values.keys() {
        ensure!(schema.def(k).is_some(), "values: a mask has no '{k}'. Did you mean {}?", nearest(k, schema.defs.iter().map(|d| d.id)).join(", "))
    }
    let found = FOUND.iter().find(|f| f.0 == what);
    let at = places(a)?;
    let outline = found.map(|f| {
        let one = matches!(f.0, "person" | "subject" | "background" | "face_skin" | "eyes" | "brows" | "lips" | "teeth");
        let mut o = if f.1 == OutlineOf::Depth { vm::depth() } else { vm::open(f.1, vm::PHOTO) };
        o.at = at.first().filter(|_| one).map(|p| p.map(|v| v as f32));
        o
    });
    ensure!(what != "person" || !at.is_empty(), "points: where the person is, [x, y] in shares of the photo (people: everybody)");
    // looked for in every photo, before anything is changed
    let mut rows: Vec<Value> = vec![];
    if let Some(o) = &outline {
        for x in &list {
            let ids: Vec<Id> = x.photos.iter().map(|c| c.id).collect();
            for (c, covers) in ids.iter().zip(vision::masks_of_photos(app, c, &x.album, &ids, o)?) {
                rows.push(json!({"photo": cid(*c), "covers": round(covers as f64, 4)}))
            }
        }
        let none = rows.iter().all(|r| r["covers"].as_f64().unwrap_or(0.0) <= 0.0);
        ensure!(!none || o.of == OutlineOf::Depth, "{}", match what {
            "sky" => "no sky was found in it".to_string(),
            "people" | "person" => "nobody was recognised in it; subject finds things".to_string(),
            "subject" | "background" => "nothing stands out from the background in it".to_string(),
            _ => "no face was found in it that is large enough".to_string(),
        })
    }
    let ranges = match what {
        "color" | "light" => {
            let has = node.and_then(|n| ed::graph_of(&p0, list[0].album.id, list[0].owner, n.into())?.node(n).cloned());
            ensure!(has.is_none() || a.str("join") != Some("add"), "join: a range of colour or light narrows a mask (intersect), or is taken out of it (subtract); another mask adds");
            list.iter().map(|x| range(app, &p0, a, what, x, node)).collect::<Result<Vec<_>>>()?
        }
        _ => vec![],
    };
    let label = if node.is_some() { "Change mask" } else { "New mask" };
    let (made, info) = app.mutate(a, label, |p| {
        let mut made = vec![];
        for (i, x) in list.iter().enumerate() {
            let n = match node {
                Some(n) => n,
                None => new_node(p, x, a.str("name").unwrap_or(""))?,
            };
            let w = match what {
                "" | "color" | "light" => None,
                _ => {
                    // (a brush over a mask of a set is of the photo that was named)
                    let ids = a.strings("ids");
                    let c = x.photos.iter().find(|c| ids.contains(&cid(c.id)) || ids.contains(&format!("media:{}", c.media))).or(x.photos.first()).context("photo")?;
                    let m = p.media.get(&c.media).cloned().context("media")?;
                    let id = p.new_id();
                    Some(Window { id, ..window(a, what, outline.as_ref(), found.is_some_and(|f| f.2), &m)? })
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
                    y.params.set_json(schema, k, v, None)?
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
/// What masks look for is looked for in photos (album, clip) where that was not done: one that a mask was pasted onto, one that joined a set, one that was turned.
pub(in crate::tools) fn find(app: &App, c: &Ctx, list: &[(Id, Id)]) {
    let p = app.project();
    let mut any = false;
    for (s, id) in list {
        let Some(s) = p.seq(*s).cloned() else { continue };
        let Some((x, m)) = s.clip(*id).and_then(|x| Some((x, p.media.get(&x.media)?))) else { continue };
        let set = p.groups.iter().find(|g| x.group != 0 && g.id == x.group);
        let all = x.grade.iter().chain(set.into_iter().flat_map(|g| g.pre.iter().chain(&g.post))).flat_map(|g| &g.nodes).flat_map(|n| &n.windows);
        for o in all.filter(|w| w.kind == WindowType::Matte && !w.disabled).filter_map(|w| w.outline.as_ref()) {
            if vm::file(m.pictured(), x.stream, &vm::piece(o, 0)).is_file() {
                continue;
            }
            any = true;
            if let Err(e) = vision::masks_of_photos(app, c, &s, &[*id], o) {
                crate::value::warn(format!("a mask of '{}' covers nothing: {e:#}", x.name))
            }
        }
    }
    if any {
        app.engine.playback.invalidate()
    }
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
            json!({"mask": format!("node:{o}/{}", n.id), "name": n.label, "of": if o == c.id { "photo" } else { "set" }, "on": n.enabled, "amount": round(n.params.f(schemas::node(), schemas::np::MIX, Time::ZERO) as f64 * 100.0, 1), "parts": parts})
        })
        .collect()
}
