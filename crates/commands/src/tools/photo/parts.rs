//! Parts of a photograph that are developed by themselves: op=mask. A mask is a node that works where its windows and its range of colours are; every part is a
//! window, found in the picture (the sky, people, what is in front, parts of faces, how near things are) or laid over it (a gradient, an ellipse, a brush).
//!
//! In a set what is found is found in each of its photos, one person (and what is of one person) wherever they are there; gradients, ellipses and ranges of colour and light lie and work alike in all of them. What is painted is
//! of one photo: a new mask by a brush is its own, and strokes over a mask of the set are there in the photo that they were painted in. A thing that was painted over is looked for in all of them.
use super::*;
use pn_vision::geom::{self, Mat3};
pub use pn_vision::geom::{apply, inverse};
use pn_vision::mask as vm;

/// What a part can be: its word, what is looked for, and that what is found is what it leaves out.
const FOUND: &[(&str, OutlineOf, bool)] = &[
    ("sky", OutlineOf::Sky, false),
    ("water", OutlineOf::Water, false),
    ("plants", OutlineOf::Plants, false),
    ("buildings", OutlineOf::Buildings, false),
    ("mountains", OutlineOf::Mountains, false),
    ("ground", OutlineOf::Ground, false),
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
pub(super) const WHAT: &[&str] = &["sky", "water", "plants", "buildings", "mountains", "ground", "subject", "background", "people", "person", "near", "face_skin", "skin", "eyes", "brows", "lips", "teeth", "hair", "clothes", "object", "brush", "linear", "radial", "color", "light"];

/// A node that works on a part of the picture.
pub fn is_mask(n: &Node) -> bool {
    n.kind == NodeType::Corrector && (!n.windows.is_empty() || ranged(n)) && !point::is_point(n)
}
/// It is the second range of a mask, which has one of the other kind already: the mask is where both are.
pub fn is_second(n: &Node) -> bool {
    n.label == ed::SECOND_RANGE && ranged(n)
}
/// The second range of a mask.
pub fn second<'a>(g: &'a Grade, mask: &Node) -> Option<&'a Node> {
    g.node(mask.key_in).filter(|n| mask.key_in != 0 && is_second(n))
}
/// It works on a range of colours or light.
pub fn ranged(n: &Node) -> bool {
    n.params.b(schemas::node(), schemas::np::QUAL_ON, Time::ZERO)
}
/// What a window of a mask is, by the words of `photo op=mask`.
pub fn kind(w: &Window) -> &'static str {
    match (w.kind, w.outline.as_ref()) {
        (WindowType::Matte, None) if w.paint.first().is_some_and(|s| is_thing(s)) => "object",
        (WindowType::Matte, None) => "brush",
        (WindowType::Matte, Some(o)) => FOUND.iter().find(|f| f.1 == o.of && f.2 == (w.invert && o.of == OutlineOf::Objects)).map_or("subject", |f| f.0),
        (WindowType::Gradient, _) => "linear",
        (WindowType::Circle, _) => "radial",
        _ => "shape",
    }
}
/// A stroke that stands for a thing (`vm::touched`).
fn is_thing(s: &MaskStroke) -> bool {
    !s.kept.is_empty() && s.soft == 0.0 && !s.erase && matches!(s.points[..], [a, b] if a[0] == b[0] || a[1] == b[1])
}
/// The masks of a photo that are of a thing (those of its set with it): whose grade, which node, the window.
pub(in crate::tools) fn things(p: &Project, c: &Clip) -> Vec<(Id, Id, Window)> {
    let set = p.groups.iter().filter(|g| c.group != 0 && g.id == c.group).flat_map(|g| [(g.id, &g.pre), (g.id, &g.post)]);
    let mut v = vec![];
    for (owner, g) in std::iter::once((c.id, &c.grade)).chain(set) {
        for n in g.iter().flat_map(|g| &g.nodes) {
            v.extend(n.windows.iter().filter(|w| kind(w) == "object").map(|w| (owner, n.id, w.clone())))
        }
    }
    v
}
/// A thing of a set that was looked for once more: what it is where it was pressed on, where that is, and which it is of those that can be meant there.
pub(in crate::tools) type Lead = (vm::Touched, [f32; 2], [u8; 2]);
/// Stroke `i` of a window, a thing on a photo (`m`), looked for once more: where it was pressed on, or (of one from before that was written) in its middle; of the things that can be meant there it is the one that was
/// chosen (`another`). In the other photos of a set it is looked for as the press did it, from the photo that was pressed on (`leads`: what was found there, by window). None: it comes out as it is.
pub(in crate::tools) fn found_again(p: &Project, w: &Window, i: usize, m: &std::sync::Arc<MediaItem>, leads: &mut std::collections::BTreeMap<Id, Lead>) -> Result<Option<MaskStroke>> {
    let s = &*w.paint[i];
    if !is_thing(s) {
        return Ok(None);
    }
    let here = |s: &MaskStroke, m: &std::sync::Arc<MediaItem>| -> Result<Option<Lead>> {
        let Some(at) = s.pressed_at.or_else(|| vm::Kept::read(&s.kept)?.innermost()) else { return Ok(None) };
        let mut all = vm::things(&*repair::picture(m)?, &[at], width(s))?;
        ensure!(!all.is_empty(), "what was pressed on in '{}' does not stand out any more", m.name);
        let (n, k) = (all.len(), usize::from(s.meant[0] > 1).min(all.len() - 1));
        Ok(Some((all.swap_remove(k), at, [k as u8 + 1, n as u8])))
    };
    let press = last_press(w);
    let lead = press.clone().find(|k| w.paint[*k].pressed_at.is_some()).unwrap_or(press.start);
    let now = if !press.contains(&i) || i == lead || s.pressed_at.is_some() {
        here(s, m)?.map(|(t, at, meant)| thing_of(s, t, Some(at), meant))
    } else {
        let of = &w.paint[lead];
        let media = p.media.get(&of.media).with_context(|| format!("media:{}", of.media))?;
        if !leads.contains_key(&w.id) && let Some(l) = here(of, media)? {
            leads.insert(w.id, l);
        }
        let Some((t, at, meant)) = leads.get(&w.id) else { return Ok(None) };
        vm::again_as(&*repair::picture(media)?, t, &[*at], width(of), &*repair::picture(m)?, meant[0] > 1)?.map(|t| thing_of(s, t, None, *meant))
    };
    Ok(now.filter(|now| now.kept != s.kept || now.meant != s.meant))
}
/// How wide the press was that a thing was found by.
fn width(s: &MaskStroke) -> f32 {
    if s.pressed_with > 0.0 { s.pressed_with } else { THING }
}
/// A stroke that stands for another thing than it does.
fn thing_of(s: &MaskStroke, t: vm::Touched, at: Option<[f32; 2]>, meant: [u8; 2]) -> MaskStroke {
    MaskStroke { points: t.points, radius: t.radius, kept: t.kept, pressed_at: at, meant, ..s.clone() }
}
/// The strokes of a window that the last press on a thing made: one of each photo that it was found in. (What was painted over them since stands behind.)
pub(in crate::tools) fn last_press(w: &Window) -> std::ops::Range<usize> {
    let end = w.paint.iter().rposition(|s| is_thing(s)).map_or(0, |i| i + 1);
    let mut from = end;
    while from > 0 && is_thing(&w.paint[from - 1]) && !w.paint[from..end].iter().any(|s| s.media == w.paint[from - 1].media) {
        from -= 1
    }
    from..end
}
/// Of the things that the last press on one can mean: which one the window is of, from 1, and how many there are (0: nobody looked). None: nothing was pressed on.
pub fn meant(w: &Window) -> Option<[u8; 2]> {
    w.paint[last_press(w)].iter().find(|s| s.pressed_at.is_some()).map(|s| s.meant)
}
/// How wide a press is, heights of the photo, when nothing says it.
const THING: f32 = 0.03;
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
/// It is painted: over the photo itself.
fn by_hand(what: &str) -> bool {
    matches!(what, "brush" | "object")
}
/// The part that is asked for, as a window; when it is drawn it lies on the photo. `o`: what is looked for.
fn window(a: &Args, what: &str, o: Option<&Outline>, invert: bool, m: &MediaItem, kept: &str, things: &[(Id, vm::Touched)], ways: u8) -> Result<Window> {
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
        "brush" | "object" => {
            w.kind = WindowType::Matte;
            w.params.set(sc, "softness", [0.0; 4], None)?;
            let s = stroke(a, p, m, kept)?;
            match what {
                "brush" => w.paint.push(s),
                // (in every photo it is where it is there)
                _ => {
                    // (where it was pressed on is known of the photo that somebody pressed on)
                    let at = vm::is_press(&s.points, s.radius, aspect as f32).then(|| s.points[0]);
                    let (with, meant) = at.map_or((0.0, [0; 2]), |_| (s.radius, [1, ways]));
                    let s = MaskStroke { soft: 0.0, press: vec![], flow: 1.0, pressed_with: with, ..MaskStroke::clone(&s) };
                    w.paint.extend(things.iter().map(|(media, t)| std::sync::Arc::new(thing_of(&MaskStroke { media: *media, ..s.clone() }, t.clone(), at.filter(|_| *media == m.id), meant))))
                }
            }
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
    Ok(std::sync::Arc::new(MaskStroke { erase: a.bool("erase").unwrap_or(false), radius: r as f32, soft: a.f64("soft").unwrap_or(0.5) as f32, frame: 0, first: 0, last: i64::from(i32::MAX), media: m.id, press: super::super::comp::pressure(a, p.len())?, points: p.iter().map(|p| p.map(|v| v as f32)).collect(), kept: kept.into(), flow: vision::flow(a)?, ..Default::default() }))
}
/// Colours or light that a mask is of: parameters of its node, and the colours that were picked.
#[derive(Clone, Debug, Default)]
struct Range {
    values: serde_json::Map<String, Value>,
    picks: Option<Vec<KeyStroke>>,
}
/// What of the parameters of a key by volume the widest range of colours and the softest one are.
pub const WIDEST: f32 = 0.2;
/// A colour in more light and in less, the one that was picked first: a thing has its colour in the sun and in the shade.
fn shades(k: &crate::key_pick::KeyColor) -> Vec<[f32; 3]> {
    // (by half stops, up to one and a half)
    let lit = |i: i32| k.rgb.map(|v| ((v * (i as f32 / 2.0 / 2.2).exp2()) * 1e4).round() / 1e4);
    let there = |c: &[f32; 3]| { let m = c.iter().copied().fold(0.0, f32::max); (0.02..=1.0).contains(&m) };
    std::iter::once(lit(0)).chain((1..=3).flat_map(|i| [lit(i), lit(-i)]).filter(there)).collect()
}
/// The colours that were picked for a range, each as a person sees it.
pub fn picks(n: &Node) -> Vec<[f32; 3]> {
    n.strokes.iter().filter_map(|s| s.colors.first().copied()).collect()
}
/// The range of colour is one that is picked: colours, how much is like them, and how soft that ends.
pub fn is_picked(n: &Node) -> bool {
    ranged(n) && n.params.value(schemas::node(), "qual_mode", Time::ZERO)[0] as i32 == 3
}
fn range(app: &App, p0: &Project, a: &Args, what: &str, x: &Place, has: Option<&Node>) -> Result<Range> {
    let mut v = serde_json::Map::new();
    let was = has.filter(|n| ranged(n) && range_kind(n) == what);
    v.insert("qual_on".into(), json!(true));
    // (a range that is there stays on its side of the mask)
    if was.is_none() || a.get("join").is_some_and(|j| j != "add") || a.get("invert").is_some() {
        v.insert("qual_invert".into(), json!((a.str("join") == Some("subtract")) != a.bool("invert").unwrap_or(false)));
    }
    let soft = a.f64("soft");
    ensure!(soft.is_none_or(|s| (0.0..=1.0).contains(&s)), "soft: 0 to 1");
    if what == "light" {
        let now = was.map(|n| n.params.value(schemas::node(), "qual_lum", Time::ZERO).map(|v| v as f64));
        let r: Vec<f64> = match (a.get("tones"), now) {
            (Some(_), _) => a.list("tones").iter().filter_map(Value::as_f64).collect(),
            (None, Some(n)) => n[..2].to_vec(),
            _ => vec![0.5, 1.0],
        };
        ensure!(matches!(r.len(), 2 | 4) && r[0] < r[1] && r.iter().all(|x| (0.0..=1.0).contains(x)), "tones: [darkest, brightest] that it is of, 0 black to 1 white, and if wanted how far it fades out below and above them");
        let [lo, hi] = match (&r[..], soft, now) {
            ([_, _, lo, hi], ..) => [*lo, *hi],
            (_, None, Some(n)) => [n[2], n[3]],
            (_, s, _) => [s.unwrap_or(0.2) * 0.5; 2],
        };
        v.insert("qual_mode".into(), json!(2));
        v.insert("qual_lum".into(), json!([r[0], r[1], lo, hi]));
        return Ok(Range { values: v, picks: None });
    }
    let width = a.f64("width");
    ensure!(width.is_none_or(|w| (0.0..=200.0).contains(&w)), "width: how much is like the colours that were picked, 0 to 100");
    let picked = was.filter(|n| is_picked(n));
    let share = |k: &str, v: f64| (k.to_string(), json!(((v * WIDEST as f64) * 1e5).round() / 1e5));
    v.extend(width.map(|w| share("qual_size", w / 100.0)));
    v.extend(soft.map(|s| share("qual_soft", s)));
    let at = places(a)?;
    // one of its colours goes
    if let Some(i) = a.i64("pick").filter(|_| a.bool("remove_it") == Some(true)) {
        let mut list = picked.map(|n| n.strokes.clone()).unwrap_or_default();
        ensure!(i >= 1 && (i as usize) <= list.len(), "pick: the range has {} colours, counted from 1", list.len());
        ensure!(list.len() > 1, "pick: it is the only colour of the range; without one there is none");
        list.remove(i as usize - 1);
        return Ok(Range { values: v, picks: Some(list) });
    }
    if at.is_empty() && (width.is_some() || soft.is_some()) && was.is_some() {
        ensure!(picked.is_some(), "width, soft: this range is one of hue, saturation and luma (values qual_hue, qual_sat, qual_lum); points pick its colour anew");
        return Ok(Range { values: v, picks: None });
    }
    ensure!(!at.is_empty(), "points: where the colour is seen in the photo, [x, y] in shares of it (several: all of these colours)");
    // what reaches the node: of a new one what comes out of the last
    let mut p = p0.clone();
    let node = match has {
        Some(n) => n.id,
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
    // (of a small pull the colours that are farthest from each other)
    let seen = crate::key_pick::stroke(&colours);
    let of = |c: &[f32; 3]| colours.iter().min_by(|a, b| far(&a.rgb, c).total_cmp(&far(&b.rgb, c)));
    let one = KeyStroke { sub: false, colors: seen.iter().take(2).filter_map(of).flat_map(shades).collect() };
    let mut list = picked.filter(|_| a.str("join") == Some("add")).map(|n| n.strokes.clone()).unwrap_or_default();
    ensure!(list.len() < PICKS, "a range has at most {PICKS} colours; take one out (pick, remove_it) before another one comes");
    list.push(one);
    v.insert("qual_mode".into(), json!(3));
    // (in the space in which colours that look alike lie beside each other)
    v.insert("qual_space".into(), json!(2));
    if picked.is_none() {
        for (k, d) in [("qual_size", 0.3), ("qual_soft", 0.2)] {
            let (k, d) = share(k, d);
            v.entry(k).or_insert(d);
        }
    }
    Ok(Range { values: v, picks: Some(list) })
}
/// Colours of one range. (With their shades not more than a key looks at: `MAX_KEY_COLORS`.)
const PICKS: usize = 6;
fn far(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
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
    if a.bool("again") == Some(true) {
        return another(app, c, a);
    }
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
        // (a mouth may be closed)
        let face = || every.iter().any(|c| p0.media.get(&c.media).is_some_and(|m| repair::picture(m).and_then(|p| vm::has_face(&p)).unwrap_or(false)));
        ensure!(!none || of == OutlineOf::Depth, "{}", match what {
            "sky" => "no sky was found in it".to_string(),
            "water" => "no water was found in it".to_string(),
            "plants" => "no plants were found in it".to_string(),
            "buildings" => "no buildings were found in it".to_string(),
            "mountains" => "no mountains were found in it".to_string(),
            "ground" => "no ground was found in it".to_string(),
            "people" | "person" => "nobody was recognised in it; subject finds things".to_string(),
            "subject" | "background" => "nothing stands out from the background in it".to_string(),
            "hair" => "no hair was found in it".to_string(),
            "clothes" => "no clothes were found in it".to_string(),
            "teeth" if none && face() => "no teeth were found in it".to_string(),
            _ => "no face was found in it that is large enough".to_string(),
        })
    }
    // (of several photos those get one that have what it is of)
    let mut list = list;
    if node.is_none() && outline.as_ref().is_some_and(|o| o.of != OutlineOf::Depth) {
        list.retain(|x| !empty.contains(&x.owner))
    }
    if matches!(what, "color" | "light") && node.is_some() && a.bool("remove_it") == Some(true) && a.get("pick").is_none() {
        return unrange(app, a, what, &list);
    }
    let ranges = match what {
        "color" | "light" => {
            let graph = node.and_then(|n| ed::graph_of(&p0, list[0].album.id, list[0].owner, n.into()));
            let has = node.and_then(|n| graph.as_deref()?.node(n).cloned());
            // (a mask that has a range of the other kind gets this one beside it)
            let has = has.map(|n| graph.as_deref().and_then(|g| second(g, &n)).filter(|_| range_kind(&n) != what).cloned().unwrap_or(n));
            // (another colour of a range of colours is one more of it)
            let more = what == "color" && has.as_ref().is_some_and(is_picked);
            ensure!(has.is_none() || more || a.str("join") != Some("add"), "join: a range of colour or light narrows a mask (intersect), or is taken out of it (subtract); another mask adds");
            // (the colour is that of the place in the first photo, whatever the others have there)
            vec![range(app, &p0, a, what, &list[0], has.as_ref())?; list.len()]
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
    // the thing that was painted over, and where it is in the other photos of a set
    let mut things: Vec<Vec<(Id, vm::Touched)>> = vec![vec![]; list.len()];
    // (how many things a press can mean there)
    let mut ways = vec![0u8; list.len()];
    if what == "object" {
        ensure!(!at.is_empty(), "points: a stroke over the thing, or around it, [x, y] each in shares of the photo");
        let (line, radius): (Vec<[f32; 2]>, f32) = (at.iter().map(|p| p.map(|v| v as f32)).collect(), a.f64("radius").unwrap_or(THING as f64) as f32);
        for ((x, t), ways) in list.iter().zip(&mut things).zip(&mut ways) {
            let media = |id: Id| p0.media.get(&id).with_context(|| format!("media:{id}"));
            let here = named(x).context("photo")?.media;
            let p = repair::picture(media(here)?)?;
            let all = vm::things(&p, &line, radius)?;
            *ways = all.len() as u8;
            let thing = all.into_iter().next().context("nothing that the stroke is over stands out as one thing: a stroke over all of it takes it")?;
            let mut others: Vec<Id> = x.photos.iter().map(|c| c.media).filter(|m| *m != here).collect();
            others.sort_unstable();
            others.dedup();
            let look = |i: usize| vm::again(&p, &thing, &line, radius, &repair::seen(media(others[i])?)?);
            let found = all_of(c, others.len(), "looking for it in the set", &look)?;
            t.push((here, thing));
            t.extend(others.into_iter().zip(found).filter_map(|(m, t)| Some((m, t?))));
            rows.extend(x.photos.iter().map(|c| json!({"photo": cid(c.id), "covers": round(t.iter().find(|t| t.0 == c.media).map_or(0.0, |t| t.1.covers as f64), 4)})))
        }
    }
    // a name of one's own; an empty one: what it is of
    let name = a.str("name").map(str::trim);
    if let Some(n) = name {
        // (Pounce knows nodes of its own by theirs)
        ensure!(n != point::POINT && n != ed::SECOND_RANGE && !settings::began(&Node { label: n.into(), ..Default::default() }), "name: '{n}' is what Pounce calls something of its own; give it another one");
        ensure!(n.chars().count() <= 100, "name: at most 100 letters")
    }
    // (whoever gave it up while it was looked for has none)
    ensure!(!(c.cancelled)(), "cancelled");
    let label = if node.is_some() { "Change mask" } else { "New mask" };
    let (made, info) = app.mutate(a, label, |p| {
        let mut made = vec![];
        for (i, x) in list.iter().enumerate() {
            let n = match x.node {
                0 => new_node(p, x, name.unwrap_or(""))?,
                n => n,
            };
            let w = match what {
                "" | "color" | "light" => None,
                _ => {
                    // (what is drawn is drawn over the first, and lies at the same place of the others; a stroke is over the photo itself)
                    let c = named(if by_hand(what) { x } else { &list[0] }).context("photo")?;
                    let m = p.media.get(&c.media).cloned().context("media")?;
                    let id = p.new_id();
                    Some(Window { id, ..window(a, what, outline.as_ref(), found.is_some_and(|f| f.2), &m, &kept[i], &things[i], ways[i])? })
                }
            };
            let wid = w.as_ref().map(|w| w.id);
            // the range is the mask's own, or stands beside one of the other kind
            let r = match ranges.get(i) {
                Some(_) => beside(p, x, n, what)?,
                None => n,
            };
            if let Some(v) = ranges.get(i).filter(|_| r != n) {
                ed::mutate_graph(p, x.album.id, x.owner, r, |g| {
                    let y = crate::there::node(g, r)?;
                    if let Some(v) = &v.picks {
                        y.strokes = v.clone()
                    }
                    v.values.iter().try_for_each(|(k, v)| y.params.set_json(schema, k, v, None))
                })?
            }
            let ranges = if r == n { &ranges[..] } else { &[] };
            let wid = ed::mutate_graph(p, x.album.id, x.owner, n, |g| {
                let y = crate::there::node(g, n)?;
                ensure!(y.kind == NodeType::Corrector, "mask: node {n} is no corrector");
                let mut at = wid;
                if let Some(w) = w {
                    // another stroke goes over the one before
                    let brush = y.windows.last_mut().filter(|l| by_hand(what) && l.kind == WindowType::Matte && l.op == w.op && a.str("join").is_none());
                    match brush {
                        Some(l) => {
                            ensure!(l.paint.len() + w.paint.len() <= MaskStroke::MOST, "there are {} strokes already", l.paint.len());
                            l.paint.extend(w.paint);
                            at = Some(l.id)
                        }
                        None => y.windows.push(w),
                    }
                }
                if let Some(v) = ranges.get(i).and_then(|r| r.picks.as_ref()) {
                    y.strokes = v.clone()
                }
                for (k, v) in ranges.get(i).into_iter().flat_map(|r| &r.values).chain(&values) {
                    if values.contains_key(k) { super::values::set(y, k, v)? } else { y.params.set_json(schema, k, v, None)? }
                }
                if let Some(v) = amount {
                    y.params.set_f(schema, "mix", (v / 100.0) as f32)?
                }
                if let Some(v) = name {
                    ensure!(is_mask(y), "mask: node {n} is no mask");
                    y.label = v.into()
                }
                Ok(at)
            })?;
            made.push((x.owner, n, wid, r))
        }
        Ok(made)
    })?;
    app.engine.playback.invalidate();
    let masks: Vec<Value> = made.iter().zip(&list).zip(&ways).map(|(((o, n, w, r), x), ways)| with(json!({"mask": format!("node:{o}/{n}"), "photos": x.photos.len()}), match w {
        Some(w) if *ways > 1 => json!({"window": format!("window:{w}"), "result": 1, "results": ways}),
        Some(w) => json!({"window": format!("window:{w}")}),
        None if r != n => json!({"range": format!("node:{o}/{r}")}),
        None => json!({}),
    })).collect();
    let mut o = json!({"mask": masks.first().map(|m| m["mask"].clone()), "masks": masks});
    if ways.iter().any(|n| *n > 1) {
        o["note"] = json!("another thing can be meant there: photo(op=mask, mask=<this one>, again=true) takes it, and once more this one")
    }
    if !rows.is_empty() {
        o["found"] = json!(rows)
    }
    Ok(with(info, o).into())
}
/// `again`: where somebody pressed on a thing, another one that can be meant there (`vm::things`), and after the last one the first; in a set it is found in its photos as the first was. `mask` is the mask, or a
/// piece of one (window:<id>); what was painted over it stays. One step.
fn another(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.begun();
    let t = a.str("mask").context("again: another thing that a press can mean, of a mask that is there (mask)")?;
    ensure!(a.str("part").is_none_or(|x| x == "object") && ["points", "join", "values", "amount", "name"].iter().all(|k| a.get(k).is_none()), "again: it takes the mask alone; everything else is said in a call of its own");
    let mut piece = None;
    let x = match t.strip_prefix("window:") {
        None => owners(app, &p0, a, "object")?.swap_remove(0),
        Some(w) => {
            let w: Id = w.parse().ok().with_context(|| format!("mask: '{t}' is no mask: node:<photo or group>/<node>, photo(op=get) tells them"))?;
            piece = Some(w);
            let has = |g: &Grade| g.nodes.iter().find(|n| n.windows.iter().any(|x| x.id == w)).map(|n| n.id);
            let of = |s: &SequenceRef, c: &ClipRef| {
                let group = p0.groups.iter().find(|g| c.group != 0 && g.id == c.group);
                let set = group.and_then(|g| g.pre.iter().chain(&g.post).find_map(|x| has(x)).map(|n| (g.id, n)));
                let (owner, node) = set.or(c.grade.as_ref().and_then(|g| has(g)).map(|n| (c.id, n)))?;
                let photos = of_album(&p0, s).into_iter().filter(|c| c.id == owner || c.group != 0 && c.group == owner).collect();
                Some(Place { album: s.clone(), owner, photos, node })
            };
            albums(&p0).find_map(|s| of_album(&p0, s).iter().find_map(|c| of(s, c))).with_context(|| format!("mask: {t} is of no photo"))?
        }
    };
    let node = format!("node:{}/{}", x.owner, x.node);
    let graph = ed::graph_of(&p0, x.album.id, x.owner, x.node.into()).context("no grade")?;
    let w = graph.node(x.node).into_iter().flat_map(|n| &n.windows).rfind(|w| piece.map_or(meant(w).is_some(), |id| w.id == id));
    let w = w.filter(|w| meant(w).is_some()).context("again: nothing in this mask was pressed on; what is found by itself, or under a stroke, is one thing")?.clone();
    let at = last_press(&w);
    let was = w.paint[at.clone()].to_vec();
    let media = |id: Id| p0.media.get(&id).with_context(|| format!("media:{id}"));
    let lead = was.iter().find(|s| s.pressed_at.is_some()).context("press")?;
    let q = lead.pressed_at.context("press")?;
    let p = repair::picture(media(lead.media)?)?;
    let all = vm::things(&p, &[q], width(lead))?;
    ensure!(all.len() > 1, "nothing else can be meant where it was pressed on: a stroke over all of the thing says which one it is, and Paint and Erase mend the mask");
    // (the one that it is, or is most like: an earlier version may have found it)
    let is = (0..all.len()).max_by(|a, b| vm::alike(&all[*a].kept, &lead.kept).total_cmp(&vm::alike(&all[*b].kept, &lead.kept))).unwrap_or(0);
    let k = (is + 1) % all.len();
    let meant = [k as u8 + 1, all.len() as u8];
    let t = &all[k];
    // (in the other photos of a set as it was there; one that has a press of its own has what can be meant by that)
    let mut others: Vec<Id> = x.photos.iter().map(|c| c.media).filter(|m| *m != lead.media).collect();
    others.sort_unstable();
    others.dedup();
    let own = |m: Id| was.iter().find(|s| s.media == m).filter(|s| s.pressed_at.is_some());
    let look = |i: usize| {
        let m = media(others[i])?;
        match own(others[i]) {
            Some(s) => { let mut v = vm::things(&*repair::picture(m)?, &[s.pressed_at.unwrap_or(q)], width(s))?; Ok((!v.is_empty()).then(|| v.swap_remove(k.min(v.len() - 1)))) }
            None => vm::again_as(&p, t, &[q], width(lead), &repair::seen(m)?, k > 0),
        }
    };
    let found = all_of(c, others.len(), "looking for it in the set", &look)?;
    let there: Vec<(Id, vm::Touched)> = std::iter::once((lead.media, t.clone())).chain(others.iter().zip(found).filter_map(|(m, t)| Some((*m, t?)))).collect();
    ensure!(!(c.cancelled)(), "cancelled");
    let covers: Vec<Value> = x.photos.iter().map(|c| json!({"photo": cid(c.id), "covers": round(there.iter().find(|t| t.0 == c.media).map_or(0.0, |t| t.1.covers as f64), 4)})).collect();
    let at_press = |m: Id| if m == lead.media { Some(q) } else { own(m).and_then(|s| s.pressed_at) };
    let now: Vec<std::sync::Arc<MaskStroke>> = there.into_iter().map(|(m, t)| std::sync::Arc::new(thing_of(&MaskStroke { media: m, ..MaskStroke::clone(lead) }, t, at_press(m), meant))).collect();
    let (_, info) = app.mutate(a, "Another result", |p| {
        ed::mutate_graph(p, x.album.id, x.owner, x.node, |g| {
            let y = crate::there::node(g, x.node)?.windows.iter_mut().find(|y| y.id == w.id).context("the window is gone")?;
            ensure!(y.paint.get(at.clone()) == Some(&was[..]), "the mask was changed while another result was looked for; ask for it again");
            ensure!(y.paint.len() - was.len() + now.len() <= MaskStroke::MOST, "there are {} strokes already", y.paint.len());
            y.paint.splice(at.clone(), now.iter().cloned());
            Ok(())
        })
    })?;
    app.engine.playback.invalidate();
    let m = json!({"mask": node, "window": format!("window:{}", w.id), "photos": x.photos.len(), "result": meant[0], "results": meant[1]});
    Ok(with(info, json!({"mask": node, "masks": [m], "found": covers})).into())
}
/// The node that a range of this kind of a mask is: the mask, or, where that has one of the other kind, one before it that is there for its key alone.
fn beside(p: &mut Project, x: &Place, n: Id, what: &str) -> Result<Id> {
    let g = ed::graph_of(p, x.album.id, x.owner, n.into()).context("no grade")?;
    let mask = g.node(n).context("no such mask")?;
    if !ranged(mask) || range_kind(mask) == what {
        return Ok(n);
    }
    if let Some(k) = second(&g, mask) {
        return Ok(k.id);
    }
    ensure!(mask.key_in == 0, "mask: node {n} takes a key of another node, which a second range would be; another mask has room for it");
    let id = p.new_id();
    ed::mutate_graph(p, x.album.id, x.owner, n, |g| {
        let i = g.nodes.iter().position(|y| y.id == n).context("no such mask")?;
        let y = &mut g.nodes[i];
        let k = Node { id, label: ed::SECOND_RANGE.into(), inputs: std::mem::replace(&mut y.inputs, vec![id]), inside: y.inside, pos: [y.pos[0] - 0.5, y.pos[1]], ..Default::default() };
        y.key_in = id;
        g.nodes.insert(i, k);
        Ok(id)
    })
}
/// A range is taken out of masks that are of something else too.
fn unrange(app: &App, a: &Args, what: &str, list: &[Place]) -> Result<Out> {
    let (masks, info) = app.mutate(a, "Change mask", |p| {
        let mut masks = vec![];
        for x in list {
            let g = ed::graph_of(p, x.album.id, x.owner, x.node.into()).context("no grade")?;
            let mask = g.node(x.node).context("no such mask")?.clone();
            let other = second(&g, &mask).cloned();
            let own = ranged(&mask) && range_kind(&mask) == what;
            match other {
                Some(k) if !own => ed::remove_node(p, x.album.id, x.owner, k.id)?,
                _ => {
                    ensure!(own, "part: the mask has no range of that kind");
                    ensure!(other.is_some() || !mask.windows.is_empty(), "part: the range is all that the mask is of; remove the mask");
                    ed::mutate_graph(p, x.album.id, x.owner, x.node, |g| {
                        let y = crate::there::node(g, x.node)?;
                        for d in schemas::node().defs.iter().filter(|d| d.group == "qualifier") {
                            y.params.reset(d.id);
                            if let Some(k) = other.as_ref().filter(|k| !k.params.is_default(d.id)) {
                                y.params.take(d.id, &k.params)
                            }
                        }
                        y.strokes = other.as_ref().map(|k| k.strokes.clone()).unwrap_or_default();
                        Ok(())
                    })?;
                    if let Some(k) = other {
                        ed::remove_node(p, x.album.id, x.owner, k.id)?
                    }
                }
            }
            masks.push(json!({"mask": format!("node:{}/{}", x.owner, x.node), "photos": x.photos.len()}))
        }
        Ok(masks)
    })?;
    app.engine.playback.invalidate();
    Ok(with(info, json!({"mask": masks.first().map(|m| m["mask"].clone()), "masks": masks})).into())
}
// ------------------------------------------------------------------ the same mask of other photos
/// Somebody, by the photos that they are known to be in and a place on them there.
pub type Who = Vec<(Id, [f32; 2])>;
/// The nodes of a photo by itself, or of a set.
fn nodes_of(p: &Project, owner: Id) -> Vec<&Node> {
    let all: Vec<&Node> = match p.groups.iter().find(|g| g.id == owner) {
        Some(g) => g.pre.iter().chain(&g.post).flat_map(|g| &g.nodes).collect(),
        None => albums(p).find_map(|s| s.clip(owner)).and_then(|c| c.grade.as_ref()).map_or(vec![], |g| g.nodes.iter().collect()),
    };
    all.into_iter().filter(|n| !is_second(n)).collect()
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
    if a.windows.len() != b.windows.len() || ranged(a) != ranged(b) || ranged(a) && (range(a) != range(b) || is_picked(a) && a.strokes != b.strokes) {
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
    // a thing that was chosen by a stroke has a stroke of its own in each photo where it was found again
    let things: Vec<&Window> = n.windows.iter().filter(|w| w.op == MaskOp::Add && kind(w) == "object").collect();
    if outlines.is_empty() && things.is_empty() {
        return None;
    }
    let thing = |c: &Clip| things.iter().any(|w| w.paint.iter().any(|s| s.media == c.media && is_thing(s)));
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
    let mut v: Vec<(Id, bool)> = albums(p).flat_map(|s| of_album(p, &s)).filter(|c| c.group == owner).map(|c| (c.id, thing(&c) || outlines.iter().any(|o| there(&c, o) == Some(true)))).collect();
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
        .flat_map(|(o, g)| g.nodes.iter().filter(|n| is_mask(n) && !is_second(n)).map(move |n| (o, n, second(g, n))))
        .map(|(o, n, beside)| {
            let parts: Vec<Value> = n
                .windows
                .iter()
                .map(|w| {
                    let o = json!({"window": format!("window:{}", w.id), "part": kind(w), "join": w.op, "invert": w.invert});
                    // (of a press: which of the things that can be meant there)
                    match meant(w) { Some([k, n]) if n > 1 => with(o, json!({"result": k, "results": n})), _ => o }
                })
                .chain(std::iter::once(n).chain(beside).filter(|n| ranged(n)).map(|n| {
                    let of = |k: &str| n.params.value(schemas::node(), k, Time::ZERO);
                    let join = if n.params.b(schemas::node(), schemas::np::QUAL_INVERT, Time::ZERO) { "subtract" } else { "intersect" };
                    let o = json!({"part": range_kind(n), "join": join});
                    let r = |v: f32| round(v as f64, 4);
                    match range_kind(n) {
                        "light" => with(o, json!({"tones": of("qual_lum").map(r)})),
                        _ if is_picked(n) => with(o, json!({"picks": picks(n), "width": r(of("qual_size")[0] / WIDEST * 100.0), "soft": r(of("qual_soft")[0] / WIDEST)})),
                        _ => o,
                    }
                }))
                .collect();
            let found = found_in(p, o, n.id).map_or(json!({}), |v| {
                let not: Vec<String> = v.iter().filter(|x| !x.1).map(|x| cid(x.0)).collect();
                json!({"found_in": v.len() - not.len(), "not_in": not})
            });
            with(json!({"mask": format!("node:{o}/{}", n.id), "name": n.label, "of": if o == c.id { "photo" } else { "set" }, "on": n.enabled, "amount": round(n.params.f(schemas::node(), schemas::np::MIX, Time::ZERO) as f64 * 100.0, 1), "parts": parts}), found)
        })
        .collect()
}
