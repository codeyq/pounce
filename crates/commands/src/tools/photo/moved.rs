//! Photos that were worked on in Lightroom: op=take_over. How they were developed (as it stands beside or in their files), a catalogue with its albums, stars, keywords and
//! second copies, and presets. What Pounce has no setting for is told, and nothing is ever written to any of these files.
use super::*;
use pn_interchange::crs::{self, Found};
use rayon::prelude::*;
use std::collections::BTreeSet;
use std::path::Path;

mod catalogue;
mod library;
mod masks;
mod presets;
pub mod said;

/// How the stored pixels of a picture lie in the photo (EXIF, 1 to 8).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lie(u8);
impl Lie {
    /// Quarters clockwise; None: it is mirrored as well.
    fn quarters(self) -> Option<u16> {
        [1, 6, 3, 8].iter().position(|o| *o == self.0).map(|q| q as u16)
    }
    pub fn on_its_side(self) -> bool {
        self.0 >= 5
    }
    /// A place of the stored picture in the photo.
    pub fn at(self, [x, y]: [f64; 2]) -> [f64; 2] {
        match self.0 {
            2 => [1.0 - x, y],
            3 => [1.0 - x, 1.0 - y],
            4 => [x, 1.0 - y],
            5 => [y, x],
            6 => [1.0 - y, x],
            7 => [1.0 - y, 1.0 - x],
            8 => [y, 1.0 - x],
            _ => [x, y],
        }
    }
    /// What is left of a photo of this size: shares of it, and degrees clockwise that it is turned by. The rectangle is turned about its own middle, the photo about its.
    fn crop(self, c: &said::Crop, (w, h): (f64, f64)) -> ([f64; 4], f64) {
        let (sw, sh) = if self.on_its_side() { (h, w) } else { (w, h) };
        let [l, t, r, b] = c.corners;
        // half of its diagonal, as it lies before it is turned
        let (x, y) = ((r - l) * sw * 0.5, (b - t) * sh * 0.5);
        let (sn, cs) = (-c.angle.to_radians()).sin_cos();
        let half = [(x * cs - y * sn).abs(), (x * sn + y * cs).abs()];
        let half = if self.on_its_side() { [half[1], half[0]] } else { half };
        let mid = self.at([(l + r) * 0.5, (t + b) * 0.5]);
        let turn = if self.0 == 1 || self.quarters().is_some() { -c.angle } else { c.angle };
        let (sn, cs) = turn.to_radians().sin_cos();
        let (u, v) = ((mid[0] - 0.5) * w, (mid[1] - 0.5) * h);
        let (u, v) = (u * cs - v * sn, u * sn + v * cs);
        ([0.5 + (u - half[0]) / w, 0.5 + (v - half[1]) / h, 2.0 * half[0] / w, 2.0 * half[1] / h], turn)
    }
}
/// What stands beside a photo, or in it, of how it was developed. (What a program made of it already is no edit that is still to be done.)
fn beside(photo: &Path) -> Result<Option<Found>> {
    let done = |f: &Found| f.settings.get("AlreadyApplied").and_then(crs::truth) == Some(true);
    let side = match info::beside(photo) {
        Some(f) => crs::read(&pn_base::bounded::read(&f, 64 << 20).with_context(|| format!("cannot read {}", f.display()))?).with_context(|| format!("{}", f.display()))?,
        None => None,
    };
    let inside = || pn_media::xmp(photo).ok().and_then(|d| crs::read(&d).ok().flatten());
    Ok(side.or_else(inside).filter(|f| !done(f)))
}
/// The code of the node whose grey is seen as this code of sRGB: curves of photographs are drawn on that scale.
fn code(d: &like::Display, seen: f64) -> f32 {
    let (mut lo, mut hi, light) = (0f32, 1f32, pn_color::Transfer::Srgb.decode(seen));
    for _ in 0..24 {
        let m = (lo + hi) * 0.5;
        if d.light(m) < light { lo = m } else { hi = m }
    }
    hi
}
/// Curves that were drawn over what is seen, as curves of the codes of the node.
fn curves(d: &like::Display, c: &[Vec<[f64; 2]>; 4]) -> Curves {
    let of = |p: &Vec<[f64; 2]>| -> Curve {
        let mut v: Curve = p.iter().map(|[x, y]| [code(d, x.clamp(0.002, 0.998)), code(d, y.clamp(0.002, 0.998))]).collect();
        // below black and above white it goes on as it is, where black and white stay
        if let (Some(a), Some(b)) = (p.first(), p.last()) {
            let (first, last) = (v[0], v[v.len() - 1]);
            v.insert(0, [0.0, if a[0] == a[1] { 0.0 } else { first[1] }]);
            v.push([1.0, if b[0] == b[1] { 1.0 } else { last[1] }])
        }
        v.dedup_by(|b, a| b[0] - a[0] < 1e-4);
        v
    };
    let [y, r, g, b] = c.each_ref().map(|p| if p.is_empty() { vec![] } else { of(p) });
    Curves { y, r, g, b, ..Default::default() }
}
/// What was done to a photo: it takes the place of what was done to it here.
pub(super) struct Edit {
    pub photo: Photo,
    pub said: said::Said,
    /// How the stored pixels lie there.
    pub orientation: Option<u8>,
}
/// What became of edits: what is not taken over, for each; photos with masks, in which what those are of is still to be looked for.
pub(super) struct Put {
    pub not: Vec<BTreeSet<&'static str>>,
    pub masked: Vec<(Id, Id)>,
    pub info: Value,
}
pub(super) fn put(app: &App, c: &Ctx, a: &Args, label: &str, all: Vec<Edit>) -> Result<Put> {
    let p0 = app.project();
    struct Ready {
        edit: Edit,
        curves: Curves,
        lies: Lie,
        /// Quarters clockwise that its file is turned by here.
        turn: Option<u16>,
    }
    // (how codes are seen is the same of all photos of a kind)
    let seen: Mutex<std::collections::HashMap<(Id, String), Option<std::sync::Arc<like::Display>>>> = Default::default();
    let one = |mut edit: Edit| -> Result<Ready> {
        ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
        let (s, k) = &edit.photo;
        let m = p0.media.get(&k.media).with_context(|| format!("media:{}", k.media))?;
        let own = Lie(pn_media::orientation(Path::new(&m.path)).unwrap_or(1));
        let mut lies = own;
        let mut turn = None;
        if let Some(o) = edit.orientation.map(Lie).filter(|o| *o != own) {
            match (o.quarters(), own.quarters()) {
                (Some(to), Some(was)) => (lies, turn) = (o, Some((to + 4 - was) % 4)),
                _ => drop(edit.said.not.insert("mirrored")),
            }
        }
        let mut curve = Curves::default();
        if edit.said.curves.iter().any(|c| !c.is_empty()) {
            let key = (s.id, format!("{} {}", m.is_raw_photo(), m.color_space()));
            let was = seen.lock().get(&key).cloned();
            let d = match was {
                Some(d) => d,
                None => {
                    let d = shown(&p0, s, k).map(std::sync::Arc::new);
                    seen.lock().insert(key, d.clone());
                    d
                }
            };
            curve = curves(&*d.context("there is no picture to go by")?, &edit.said.curves)
        }
        Ok(Ready { edit, curves: curve, lies, turn })
    };
    let ready: Vec<Ready> = all.into_par_iter().map(one).collect::<Result<_>>()?;
    let (_, info) = app.mutate(a, label, |p| {
        for q in 0..4u16 {
            // (one that nobody turned there is as its file says)
            let is = |r: &&Ready| r.turn == Some(q) || q == 0 && r.turn.is_none() && p.media.get(&r.edit.photo.1.media).is_some_and(|m| m.decode.turn != 0);
            let v: Vec<Photo> = ready.iter().filter(is).map(|r| r.edit.photo.clone()).collect();
            if !v.is_empty() {
                on_its_side(p, &v, values::By::to(q as f64 * 90.0))?;
            }
        }
        ready.iter().try_for_each(|r| one_photo(p, &r.edit.photo, &r.edit.said, &r.curves, r.lies).with_context(|| format!("'{}'", r.edit.photo.1.name)))
    })?;
    let masked: Vec<(Id, Id)> = ready.iter().filter(|r| !r.edit.said.masks.is_empty()).map(|r| (r.edit.photo.0.id, r.edit.photo.1.id)).collect();
    Ok(Put { not: ready.into_iter().map(|r| r.edit.said.not).collect(), masked, info })
}
/// The node and the effects that values are.
fn built(x: &said::Said) -> Result<(Node, Vec<Effect>)> {
    let s = schemas::node();
    let (mut n, mut fx) = (Node::default(), vec![]);
    let mut beside: Vec<(String, Value)> = vec![];
    for (k, v) in &x.values {
        let (lo, hi) = match s.def(k) {
            _ if effects::is(k) => effects::range(k),
            _ if values::is(k) || values::FACTORS.contains(&k.as_str()) => (-100.0, 100.0),
            Some(d) => (d.min, d.max),
            None => bail!("there is no '{k}'"),
        };
        let v = json!(round(v.clamp(lo as f64, hi as f64), 3));
        if effects::is(k) { beside.push((k.clone(), v)) } else { values::set(&mut n, k, &v)? }
    }
    x.node.iter().try_for_each(|(k, v)| n.params.set(s, k, *v, None))?;
    let ids: Vec<Id> = (1..=beside.len() as Id).collect();
    effects::set(&mut fx, &ids, &beside.iter().map(|b| (&b.0, &b.1)).collect::<Vec<_>>())?;
    for (kind, k, v) in &x.fx {
        if let Some((e, s)) = fx.iter_mut().find(|e| e.kind == *kind).zip(schemas::video_fx(kind)) {
            let d = s.def(k).with_context(|| format!("{kind} has no '{k}'"))?;
            e.params.set_f(s, k, (*v as f32).clamp(d.min, d.max))?
        }
    }
    ed::as_photographs(&mut n)?;
    Ok((n, fx))
}
fn one_photo(p: &mut Project, (s, k): &Photo, x: &said::Said, c: &Curves, lies: Lie) -> Result<()> {
    let (mut n, fx) = built(x)?;
    n.curves = c.clone();
    let m = p.media.get(&k.media).cloned().with_context(|| format!("media:{}", k.media))?;
    let mut masks = masks::nodes(&x.masks, &m, lies)?;
    masks.iter_mut().try_for_each(ed::as_photographs)?;
    let l = Lies { turn: 0.0, tilt: [0.0; 2], bent: 0.0, flip: (false, false), ..Lies::of(s, k, &m) };
    let (crop, turn) = match &x.crop {
        None => ([0.0, 0.0, 1.0, 1.0], 0.0),
        Some(c) => {
            let (r, turn) = lies.crop(c, l.size);
            // (its numbers are rounded: what would reach beyond the photo by a part of a pixel is as much smaller)
            let less = |k: f64| [r[0] + r[2] * k * 0.5, r[1] + r[3] * k * 0.5, r[2] * (1.0 - k), r[3] * (1.0 - k)];
            let fits = (0..=40).map(|i| less(i as f64 * 0.0005)).find(|r| r[0] >= -1e-9 && r[1] >= -1e-9 && r[0] + r[2] <= 1.0 + 1e-9 && r[1] + r[3] <= 1.0 + 1e-9 && l.holds(*r, turn));
            (fits.unwrap_or(r), turn)
        }
    };
    let white = x.white.map_or([Value::Null, Value::Null], |w| w.map(|v| json!(v)));
    let [kelvin, tint] = white;
    let raw = [("raw_temperature", kelvin), ("raw_tint", tint)];
    copy::took(p, s.id, k, copy::Took { node: n, masks, fx, crop, turn, raw: &raw })
}
/// What is not taken over, in words, with how many photos have it.
pub(super) fn left(all: &[BTreeSet<&'static str>]) -> Value {
    let mut v = serde_json::Map::new();
    for (k, en, _) in said::NOT {
        let n = all.iter().filter(|x| x.contains(k)).count();
        if n > 0 {
            v.insert(en.into(), json!(n));
        }
    }
    Value::Object(v)
}
pub(super) fn take_over(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    if let Some(f) = a.str("path") {
        let f = abs_path(f);
        ensure!(f.exists(), "there is no {}", f.display());
        return if f.is_dir() || pn_base::file_ext(&f.to_string_lossy()) == "xmp" { presets::take(app, c, a, &f) } else { library::take(app, c, a, &f) };
    }
    let p0 = app.begun();
    let list = photos(&p0, a)?;
    ensure!(!list.is_empty(), "there is no photo in it");
    let done = std::sync::atomic::AtomicUsize::new(0);
    let read = |x: &Photo| -> Result<Option<Found>> {
        ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
        let m = p0.media.get(&x.1.media).with_context(|| format!("media:{}", x.1.media))?;
        let f = beside(Path::new(&m.path));
        (c.progress)(done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f64 / list.len() as f64, "reading edits");
        f
    };
    let found: Vec<Option<Found>> = list.par_iter().map(read).collect::<Result<_>>()?;
    let without: Vec<String> = list.iter().zip(&found).filter(|x| x.1.is_none()).map(|x| cid(x.0.1.id)).collect();
    let raw = |x: &Photo| p0.media.get(&x.1.media).is_some_and(|m| m.is_raw_photo());
    let all: Vec<Edit> = list.into_iter().zip(found).filter_map(|(photo, f)| f.map(|f| Edit { said: said::read(&f.settings, raw(&photo)), photo, orientation: f.orientation })).collect();
    ensure!(!all.is_empty(), "no edit of another program stands beside {} or in {}. In Lightroom, Metadata > Save Metadata to Files writes them out", if without.len() == 1 { "this photo" } else { "these photos" }, if without.len() == 1 { "it" } else { "them" });
    let photos: Vec<Photo> = all.iter().map(|e| e.photo.clone()).collect();
    let Put { not, masked, info } = put(app, c, a, "Take over edits", all)?;
    if !app.rehearsing(a) && !masked.is_empty() {
        parts::find(app, c, &masked)
    }
    let row = |(x, n): (&Photo, &BTreeSet<&'static str>)| {
        let mut o = json!({"clip": cid(x.1.id), "media": mid(x.1.media)});
        if !n.is_empty() {
            o["not_taken_over"] = json!(said::NOT.iter().filter(|x| n.contains(x.0)).map(|x| x.1).collect::<Vec<_>>())
        }
        o
    };
    let mut o = json!({"photos": photos.iter().zip(&not).take(200).map(row).collect::<Vec<_>>(), "edits": photos.len(), "not_taken_over": left(&not)});
    if !without.is_empty() {
        o["without"] = json!(without.iter().take(200).collect::<Vec<_>>());
        o["without_count"] = json!(without.len())
    }
    Ok(with(info, o).into())
}
