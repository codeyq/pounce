//! What a photo gets on its way out: sharpness for what it is seen on and a watermark (the one of renders), at the size of the file that is written; and presets of
//! exports, kept for all projects.
use super::*;
use pn_engine::burnin::Marks;
use pn_engine::export::ExportSettings;
use rayon::prelude::*;
use serde_json::Map;
use std::sync::Arc;

pub(super) const SHARPEN: &[&str] = &["off", "screen", "paper"];
/// What a preset of an export holds: arguments of `export`.
const KEYS: &[&str] = &["format", "within", "quality", "space", "name", "metadata", "location", "artist", "copyright", "sharpen", "sharpness", "watermark", "watermark_position", "watermark_size", "watermark_opacity", "border", "border_shape", "border_words", "folder", "hdr"];
/// Presets that are always there.
const BUILT_IN: [(&str, &str, &str, &str); 5] = [
    ("full", "Full size", "原尺寸", r#"{"format": "jpeg", "quality": 0.95, "space": "srgb"}"#),
    ("web", "For the web, 2048 px", "网页 2048 像素", r#"{"format": "jpeg", "quality": 0.85, "space": "srgb", "within": {"long": 2048}, "sharpen": "screen", "metadata": "all"}"#),
    ("small", "Small, 1200 px", "小图 1200 像素", r#"{"format": "jpeg", "quality": 0.8, "space": "srgb", "within": {"long": 1200}, "sharpen": "screen", "metadata": "none"}"#),
    ("border", "With a border, 2048 px", "带边框 2048 像素", r#"{"format": "jpeg", "quality": 0.9, "space": "srgb", "within": {"long": 2048}, "sharpen": "screen", "metadata": "all", "border": "white"}"#),
    ("print", "For printing, 16 bit", "打印 16 位", r#"{"format": "tiff", "space": "adobe-rgb", "sharpen": "paper"}"#),
];
/// The preset that the new job of an album has until another one is chosen, and what it says.
pub const FIRST: &str = BUILT_IN[0].0;
pub fn first() -> pn_model::PhotoJob {
    serde_json::from_str(BUILT_IN[0].3).unwrap_or_default()
}

// ------------------------------------------------------------------ the picture
/// Rows of a picture on their way: the number of the first one, and their pixels.
type Give<'a> = &'a mut dyn FnMut(usize, &mut [[f32; 4]]);
/// Detail of the lightness that is finer than so many pixels is made stronger, of a picture whose rows come one behind the other: they go on as soon as those are there that they are
/// compared with.
struct Sharper {
    w: usize,
    h: usize,
    /// How many pixels around one are looked at, their weights, and the sum of those.
    r: isize,
    k: Vec<f32>,
    sum: f32,
    amount: f32,
    /// The rows that are kept, from this one on: their pixels, their lightness, and that blurred along each row. The next one that goes on.
    first: usize,
    px: Vec<[f32; 4]>,
    y: Vec<f32>,
    a: Vec<f32>,
    next: usize,
}
fn at(n: usize, x: isize) -> usize {
    x.clamp(0, n as isize - 1) as usize
}
impl Sharper {
    /// None: nothing is done to it.
    fn of((w, h): (u32, u32), sigma: f32, amount: f32) -> Option<Sharper> {
        if amount <= 0.0 || w < 3 || h < 3 {
            return None;
        }
        let r = (sigma * 3.0).ceil() as isize;
        let k: Vec<f32> = (-r..=r).map(|x| (-(x * x) as f32 / (2.0 * sigma * sigma)).exp()).collect();
        let sum = k.iter().sum();
        Some(Sharper { w: w as usize, h: h as usize, r, k, sum, amount, first: 0, px: vec![], y: vec![], a: vec![], next: 0 })
    }
    fn put(&mut self, from: usize, px: &[[f32; 4]], give: Give) {
        let (w, h, r, sum, amount) = (self.w, self.h, self.r, self.sum, self.amount);
        debug_assert_eq!(from, self.first + self.y.len() / w);
        let had = self.y.len();
        self.px.extend_from_slice(px);
        self.y.par_extend(px.par_iter().map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]));
        self.a.resize(self.y.len(), 0.0);
        let (y, k) = (&self.y, &self.k);
        self.a[had..].par_chunks_mut(w).zip(y[had..].par_chunks(w)).for_each(|(o, y)| (0..w).for_each(|x| o[x] = (-r..=r).zip(k).map(|(d, k)| y[at(w, x as isize + d)] * k).sum::<f32>() / sum));
        // those that have all around them
        let end = from + px.len() / w;
        let (next, end) = (self.next, if end >= h { h } else { end.saturating_sub(r as usize) });
        if end <= next {
            return;
        }
        let (first, a) = (self.first, &self.a);
        let span = (next - first) * w..(end - first) * w;
        self.px[span.clone()].par_chunks_mut(w).zip(y[span.clone()].par_chunks(w)).enumerate().for_each(|(i, (p, y))| {
            for x in 0..w {
                let b = (-r..=r).zip(k).map(|(d, k)| a[(at(h, (next + i) as isize + d) - first) * w + x] * k).sum::<f32>() / sum;
                // (what is flat stays to the bit: the sum of the weights is not quite 1)
                if (y[x] - b).abs() > 1e-6 {
                    (0..3).for_each(|c| p[x][c] += (y[x] - b) * amount)
                }
            }
        });
        give(next, &mut self.px[span]);
        // (those that the next ones are compared with stay)
        self.next = end;
        let gone = (end.saturating_sub(r as usize).max(first) - first) * w;
        self.first += gone / w;
        drop((self.px.drain(..gone), self.y.drain(..gone), self.a.drain(..gone)))
    }
}
/// What lies over a picture, where something does: of each row from where on, and its pixels, multiplied by how much they cover.
pub(super) struct Over {
    w: usize,
    rows: Vec<(usize, Vec<[f32; 4]>)>,
}
impl Over {
    pub fn new(w: usize) -> Over {
        Over { w, rows: vec![] }
    }
    pub fn put(&mut self, from: usize, px: &[[f32; 4]]) {
        let of = |r: &[[f32; 4]]| {
            let seen = |p: &[f32; 4]| *p != [0.0; 4];
            let Some(a) = r.iter().position(seen) else { return (0, vec![]) };
            (a, r[a..=r.iter().rposition(seen).unwrap_or(a)].to_vec())
        };
        self.rows.resize(self.rows.len().max(from), (0, vec![]));
        self.rows.truncate(from);
        self.rows.par_extend(px.par_chunks(self.w).map(of))
    }
    pub fn lie(&self, from: usize, px: &mut [[f32; 4]]) {
        px.par_chunks_mut(self.w).enumerate().for_each(|(i, r)| {
            let none = (0, vec![]);
            let (at, over) = self.rows.get(from + i).unwrap_or(&none);
            for (x, p) in r.iter_mut().enumerate() {
                let m = x.checked_sub(*at).and_then(|x| over.get(x)).copied().unwrap_or_default();
                (0..3).for_each(|c| p[c] = p[c] * (1.0 - m[3]) + m[c])
            }
        })
    }
}
/// The last that is done to a picture: sharpness for what it is seen on, and a watermark. Its rows come one behind the other, and go on so.
pub(super) struct Last {
    sharper: Option<Sharper>,
    over: Option<Over>,
}
impl Last {
    pub fn of(app: &App, p: &ProjectRef, size: (u32, u32), space: &str, album: &SequenceRef, c: &Clip, a: &Args) -> Result<Last> {
        let k = a.f64("sharpness").unwrap_or(50.0) as f32 / 50.0;
        // ink spreads: paper takes more, and wider
        let sharper = match a.str("sharpen") {
            Some("screen") => Sharper::of(size, 0.6, 0.5 * k),
            Some("paper") => Sharper::of(size, 1.1, 0.9 * k),
            _ => None,
        };
        let over = match mark(a)? {
            Some(set) => marked(app, p, size, space, album, c, &set)?,
            None => None,
        };
        Ok(Last { sharper, over })
    }
    pub fn put(&mut self, from: usize, px: &[[f32; 4]], give: &mut dyn FnMut(usize, &[[f32; 4]])) {
        let over = &self.over;
        let mut end = |from: usize, px: &mut [[f32; 4]]| {
            over.iter().for_each(|o| o.lie(from, px));
            give(from, px)
        };
        match &mut self.sharper {
            Some(s) => s.put(from, px, &mut end),
            None if over.is_some() => end(from, &mut px.to_vec()),
            None => give(from, px),
        }
    }
}
/// What the marks of a render need can be read (the picture of a watermark).
fn unread(p: &Project, album: &SequenceRef, c: &Clip, set: &ExportSettings) -> Result<Option<Marks>> {
    let Some(marks) = Marks::of(set, p, album) else { return Ok(None) };
    let t = moment(album, c);
    let unread = marks.unread(album, (t, t + album.rate.frame_dur()));
    ensure!(unread.is_empty(), "{}", unread.join("; "));
    Ok(Some(marks))
}
/// Asked of a photo before its job is queued: what would keep its marks from being drawn.
pub(super) fn ready(p: &Project, album: &SequenceRef, c: &Clip, a: &Args) -> Result<()> {
    match mark(a)? {
        Some(set) => unread(p, album, c, &set).map(drop),
        None => Ok(()),
    }
}
/// The marks of a render over a photo of this size, as large against it as against a film.
fn marked(app: &App, p: &ProjectRef, (w, h): (u32, u32), space: &str, album: &SequenceRef, c: &Clip, set: &ExportSettings) -> Result<Option<Over>> {
    let Some(marks) = unread(p, album, c, set)? else { return Ok(None) };
    let t = moment(album, c);
    let first = p.next_id;
    let media = marks.media(first);
    let clips = marks.clips(p, album, t, (w, h), first + media.len() as u64 + 1, first);
    // (what is transparent comes multiplied)
    let mut over = Over::new(w as usize);
    laid(app, p, Laid { size: (w, h), space, rate: album.rate, at: t, clear: true }, media, clips, &mut |from, px| over.put(from, px))?;
    Ok(Some(over))
}
/// A picture of clips that lie over one another: how large it is, in which colours, at which time, and whether nothing is where none of them is.
pub(super) struct Laid<'a> {
    pub size: (u32, u32),
    pub space: &'a str,
    pub rate: FrameRate,
    pub at: Time,
    pub clear: bool,
}
/// Draws clips of a timeline of their own. Media that they need has the ids from the next of the project on.
pub(super) fn laid(app: &App, p: &ProjectRef, l: Laid, media: Vec<MediaItem>, clips: Vec<Clip>, take: &mut dyn FnMut(usize, &[[f32; 4]])) -> Result<()> {
    let (w, h) = l.size;
    let mut q = Project::clone(p);
    let free = q.next_id + media.len() as u64;
    let n = clips.len() as u64;
    media.into_iter().for_each(|m| drop(q.media.insert(m.id, Arc::new(m))));
    let mut s = Sequence { id: free, rate: l.rate, width: w, height: h, ..Default::default() };
    s.video = clips.into_iter().enumerate().map(|(k, c)| Arc::new(Track { id: free + 1 + n + k as u64, clips: vec![Arc::new(Clip { id: free + 1 + k as u64, ..c })], ..Default::default() })).collect();
    q.next_id = free + 2 + 2 * n;
    let s = Arc::new(s);
    q.sequences.insert(s.id, s.clone());
    let q = Arc::new(q);
    let o = RenderOpts { quality: Quality::High, exact: true, transparent: l.clear, output: Some(l.space.into()), ..RenderOpts::new(w, h) };
    app.engine.picture_rows(&Plan::build(&q, &s, l.rate.snap_down(l.at), &o), pn_gpu::fmt::RGBA32F, [0, 0, w, h], take).map(drop)
}
/// The settings of a watermark that a call has, by the names of renders.
fn mark(a: &Args) -> Result<Option<ExportSettings>> {
    let Some(text) = a.str("watermark").filter(|w| !w.trim().is_empty()) else { return Ok(None) };
    let d = ExportSettings::default();
    let place = a.str("watermark_position").unwrap_or("bottom_right");
    ensure!(pn_engine::burnin::PLACES.contains(&place), "watermark_position: one of {}", pn_engine::burnin::PLACES.join(", "));
    let n = |k: &str, d: f32| -> Result<f32> { let v = a.f64(k).map_or(d, |v| v as f32); ensure!((0.0..=100.0).contains(&v), "{k} {v} is outside of 0..100"); Ok(v) };
    Ok(Some(ExportSettings { watermark: text.into(), watermark_position: place.into(), watermark_size: n("watermark_size", d.watermark_size)?, watermark_opacity: n("watermark_opacity", d.watermark_opacity)?, burn_project: false, burn_timecode: false, burn_annotations: false, ..d }))
}
/// Asked before the first photo is developed.
pub(super) fn check(a: &Args) -> Result<()> {
    let s = a.str("sharpen").unwrap_or("off");
    ensure!(SHARPEN.contains(&s), "sharpen: '{s}' is none of {}", SHARPEN.join(", "));
    let k = a.f64("sharpness").unwrap_or(50.0);
    ensure!((0.0..=100.0).contains(&k), "sharpness {k} is outside of 0..100");
    border::of(a)?;
    mark(a).map(drop)
}
/// The same of a picture that is there.
pub(super) fn finish(app: &App, p: &ProjectRef, i: &mut pn_media::Image, album: &SequenceRef, c: &Clip, a: &Args) -> Result<()> {
    let mut last = Last::of(app, p, (i.w, i.h), &i.color_space, album, c, a)?;
    if last.sharper.is_some() || last.over.is_some() {
        through(i, &mut |from, px, give| last.put(from, px, give))
    }
    Ok(())
}
/// Rows of a picture go through something that gives each of them back, not before it has come.
fn through(i: &mut pn_media::Image, f: &mut dyn FnMut(usize, &[[f32; 4]], &mut dyn FnMut(usize, &[[f32; 4]]))) {
    const ROWS: usize = 256;
    let w = i.w as usize;
    for from in (0..i.h as usize).step_by(ROWS) {
        let rows = i.px[from * w..].chunks(ROWS * w).next().map(<[_]>::to_vec).unwrap_or_default();
        f(from, &rows, &mut |from, px| i.px[from * w..][..px.len()].copy_from_slice(px))
    }
}

// ------------------------------------------------------------------ presets
const MARK: &str = "pounce_photo_export";
fn folder() -> PathBuf {
    support_dir().join("Photo Exports")
}
fn file_of(name: &str) -> Result<PathBuf> {
    one_part("preset", name.trim())?;
    Ok(folder().join(format!("{}.pouncephotos", name.trim())))
}
/// A preset: its name, and arguments of `export`.
pub struct Preset {
    /// What it is called by: of one of Pounce's a word.
    pub id: String,
    pub name: String,
    /// Of one of Pounce's: English and Chinese.
    pub names: Option<(&'static str, &'static str)>,
    pub own: bool,
    pub values: Map<String, Value>,
}
fn read(f: &std::path::Path) -> Result<Map<String, Value>> {
    let d = pn_base::bounded::read(f, 1 << 20)?;
    let v: Value = serde_json::from_slice(&d).context("it is not JSON")?;
    ensure!(v[MARK].is_number(), "no preset of a photo export is in the file");
    v["values"].as_object().cloned().context("no values are in the file")
}
pub fn presets() -> Vec<Preset> {
    let built = BUILT_IN.iter().map(|(id, name, zh, v)| Preset { id: id.to_string(), name: name.to_string(), names: Some((name, zh)), own: false, values: serde_json::from_str(v).unwrap_or_default() });
    let mut own: Vec<Preset> = std::fs::read_dir(folder()).into_iter().flatten().flatten().filter_map(|e| {
        let name = e.file_name().to_str()?.strip_suffix(".pouncephotos")?.to_string();
        Some(Preset { id: name.clone(), names: None, values: read(&e.path()).ok().filter(|_| !name.starts_with('.'))?, own: true, name })
    }).collect();
    own.sort_by(|a, b| pn_engine::files::natural_cmp(&a.name, &b.name));
    built.chain(own).collect()
}
pub(super) fn list() -> Result<Out> {
    Ok(json!({"presets": presets().iter().map(|p| json!({"preset": p.id, "name": p.name, "own": p.own, "values": p.values})).collect::<Vec<_>>(), "folder": folder()}).into())
}
/// A preset of one's own that a call takes: what it makes of it is also of the agents who made it (`makers`).
pub(super) fn used(p: &Preset) {
    if p.own {
        crate::makers::library_used("Photo Exports", &crate::makers::entry(&p.values))
    }
}
/// Arguments of a call as they are kept.
pub(super) fn save(a: &Args) -> Result<Out> {
    let name = a.need("preset")?.trim();
    ensure!(!BUILT_IN.iter().any(|b| b.0 == name), "'{name}' is a preset of Pounce; choose another name");
    let v = a.get("values").and_then(Value::as_object).context("values is required: {format: jpeg, within: {long: 2048}, sharpen: screen}")?;
    if let Some(k) = v.keys().find(|k| !KEYS.contains(&k.as_str())) {
        bail!("values: an export has no '{k}'. Did you mean {}?", nearest(k, KEYS.iter().copied()).join(", "))
    }
    check(&Args::new(json!(v))?)?;
    let f = file_of(name)?;
    ensure!(a.bool("overwrite") == Some(true) || !f.exists(), "a preset is called '{name}' already; overwrite=true replaces it");
    if a.bool("dry_run") != Some(true) {
        std::fs::create_dir_all(folder())?;
        write_own(&f, &serde_json::to_vec_pretty(&json!({MARK: 1, "values": v}))?, Taken::said(a.bool("overwrite") == Some(true)))?;
        crate::makers::library_kept("Photo Exports", &crate::makers::entry(v), &[]);
    }
    Ok(json!({"preset": name, "values": v}).into())
}
/// It is taken off the list and kept, until another one of its name is removed.
pub(super) fn remove(a: &Args) -> Result<Out> {
    let name = a.need("preset")?.trim();
    ensure!(!BUILT_IN.iter().any(|b| b.0 == name), "'{name}' is a preset of Pounce and stays");
    let f = file_of(name)?;
    ensure!(f.is_file(), "there is no preset '{name}'");
    let to = folder().join("Removed");
    if a.bool("dry_run") != Some(true) {
        std::fs::create_dir_all(&to)?;
        // (one of that name that was removed before stays too)
        sys::rename_new(&f, &pn_engine::job::free_path(&to.join(format!("{name}.pouncephotos"))))?
    }
    Ok(json!({"removed": name, "kept_in": to}).into())
}
/// An export for each preset; of several each has a folder of its own. What the call says itself goes before what a preset says.
pub(super) fn several(app: &App, ctx: &Ctx, a: &Args) -> Result<Out> {
    let (names, all) = (a.strings("presets"), presets());
    let found: Vec<&Preset> = names.iter().map(|n| all.iter().find(|p| p.id == *n || p.name == *n).with_context(|| format!("there is no preset '{n}': {}", all.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(", ")))).collect::<Result<_>>()?;
    ensure!(!found.is_empty(), "presets is an empty list");
    // (what is made of a preset of the library is also of the agents who made it)
    found.iter().filter(|p| p.own).for_each(|p| used(p));
    let calls: Vec<Args> = found.iter().map(|p| {
        let mut v = p.values.clone();
        a.map().iter().filter(|x| !x.1.is_null() && *x.0 != "presets").for_each(|(k, x)| drop(v.insert(k.clone(), x.clone())));
        if let (true, Some(d)) = (found.len() > 1, v.get("folder").and_then(Value::as_str)) {
            v["folder"] = json!(PathBuf::from(d).join(p.name.replace(['/', ':'], "-")))
        }
        Args::new(json!(v))
    }).collect::<Result<_>>()?;
    let mut rows = vec![];
    for (k, (p, c)) in found.iter().zip(&calls).enumerate() {
        let part = |x: f64, what: &str| (ctx.progress)((k as f64 + x) / found.len() as f64, &if found.len() > 1 { format!("{}: {what}", p.name) } else { what.to_string() });
        let mut o = super::queued::export(app, &Ctx { progress: &part, cancelled: ctx.cancelled, actor: ctx.actor }, c).with_context(|| format!("preset '{}' ({k} of {} were written)", p.name, found.len()))?.json;
        o["preset"] = json!(p.id);
        rows.push(o)
    }
    Ok(if rows.len() == 1 { rows.remove(0) } else { json!({"exports": rows}) }.into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets_of_pounce_are_exports() {
        for (id, _, _, v) in BUILT_IN {
            let v: Map<String, Value> = serde_json::from_str(v).unwrap();
            assert!(v.keys().all(|k| KEYS.contains(&k.as_str())), "{id}");
            check(&Args::new(json!(v)).unwrap()).unwrap();
            assert!(v.get("format").and_then(Value::as_str).is_none_or(|f| FORMATS.contains(&f)));
            assert!(v.get("space").and_then(Value::as_str).is_none_or(|s| pn_color::find_space(s).is_some()), "{id}");
        }
    }
    /// An edge becomes steeper on both sides of it, what is flat stays, and colour does not move.
    #[test]
    fn edges_become_sharper() {
        let mut i = pn_media::Image { w: 16, h: 8, px: (0..128).map(|k| if k % 16 < 8 { [0.2, 0.3, 0.4, 1.0] } else { [0.6, 0.7, 0.8, 1.0] }).collect(), color_space: "srgb".into() };
        let was = i.px.clone();
        let mut s = Sharper::of((16, 8), 0.6, 0.5).unwrap();
        through(&mut i, &mut |from, px, give| s.put(from, px, &mut |from, px| give(from, px)));
        assert_eq!(i.px[2], was[2]);
        assert!(i.px[7][0] < was[7][0] - 0.01 && i.px[8][0] > was[8][0] + 0.01);
        assert!((i.px[8][2] - i.px[8][0] - 0.2).abs() < 1e-5);
    }
    /// A picture whose rows come some at a time becomes what it becomes when it is there as a whole, bit for bit: sharper (each pixel less its lightness blurred along the rows, then along
    /// the columns), with something over a part of it, and smaller. Each row goes on once, in their order.
    #[test]
    fn rows_come_some_at_a_time() {
        let (w, h) = (57usize, 83usize);
        let mut x = 7u64;
        let px: Vec<[f32; 4]> = (0..w * h).map(|i| std::array::from_fn(|c| {
            x = x.wrapping_mul(0x5851f42d4c957f2d).wrapping_add(1442695040888963407);
            // (a part of it is flat; some of it is below black)
            if c == 3 { 1.0 } else if i % w < 20 && i < w * 30 { 0.25 } else { (x >> 40) as f32 / (1u64 << 24) as f32 * 1.2 - 0.1 }
        })).collect();
        // what lies over it: nothing in most rows, a piece of some, all of one
        let over: Vec<[f32; 4]> = (0..w * h).map(|i| if i / w == 50 || ((60..70).contains(&(i / w)) && (30..41).contains(&(i % w))) { [0.1, 0.2, 0.05, 0.5] } else { [0.0; 4] }).collect();
        for (sigma, amount, marked) in [(0.6, 0.5, false), (1.1, 0.9, true), (0.6, 0.0, true), (1.1, 1.8, false)] {
            // as it is worked out of all of it
            let mut want = px.clone();
            if amount > 0.0 {
                let y: Vec<f32> = px.iter().map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).collect();
                let r = (sigma * 3.0f32).ceil() as isize;
                let k: Vec<f32> = (-r..=r).map(|x| (-(x * x) as f32 / (2.0 * sigma * sigma)).exp()).collect();
                let sum: f32 = k.iter().sum();
                let a: Vec<f32> = (0..w * h).map(|i| (-r..=r).zip(&k).map(|(d, k)| y[i / w * w + at(w, (i % w) as isize + d)] * k).sum::<f32>() / sum).collect();
                let b: Vec<f32> = (0..w * h).map(|i| (-r..=r).zip(&k).map(|(d, k)| a[at(h, (i / w) as isize + d) * w + i % w] * k).sum::<f32>() / sum).collect();
                (0..w * h).filter(|i| (y[*i] - b[*i]).abs() > 1e-6).for_each(|i| (0..3).for_each(|c| want[i][c] += (y[i] - b[i]) * amount));
                assert!(want != px)
            }
            if marked {
                want.iter_mut().zip(&over).for_each(|(p, m)| (0..3).for_each(|c| p[c] = p[c] * (1.0 - m[3]) + m[c]))
            }
            for n in [1, 2, 7, 40, h] {
                let mut o = Over::new(w);
                over.chunks(n * w).enumerate().for_each(|(i, r)| o.put(i * n, r));
                let mut last = Last { sharper: Sharper::of((w as u32, h as u32), sigma, amount), over: marked.then_some(o) };
                let mut got: Vec<[f32; 4]> = vec![];
                let mut most = 0;
                px.chunks(n * w).enumerate().for_each(|(i, r)| {
                    last.put(i * n, r, &mut |from, px| {
                        assert_eq!(from * w, got.len(), "a row is missing, or comes twice");
                        got.extend_from_slice(px)
                    });
                    most = most.max(last.sharper.as_ref().map_or(0, |s| s.y.len() / w))
                });
                let bits = |v: &[[f32; 4]]| v.iter().map(|p| p.map(f32::to_bits)).collect::<Vec<_>>();
                assert!(bits(&got) == bits(&want), "{sigma} {amount} {marked}, {n} rows at a time");
                assert!(most <= n + 8, "{most} rows are kept, of {n} that come at a time")
            }
        }
        // smaller
        let (tw, th) = (23usize, 31usize);
        let mut whole = Smaller::new([w as u32, h as u32], [tw as u32, th as u32], "srgb");
        whole.put(0, &px);
        let whole = whole.done().px;
        for n in [1, 2, 7, 40] {
            let mut s = Smaller::new([w as u32, h as u32], [tw as u32, th as u32], "srgb");
            px.chunks(n * w).enumerate().for_each(|(i, r)| s.put(i * n, r));
            assert!(s.done().px.iter().zip(&whole).all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits)), "{n} rows at a time")
        }
        let mean = |v: &[[f32; 4]]| v.iter().map(|p| pn_color::space("srgb").tf.decode(p[1] as f64)).sum::<f64>() / v.len() as f64;
        assert!((mean(&whole) - mean(&px)).abs() < 1e-3, "{} {}", mean(&whole), mean(&px));
    }
}
