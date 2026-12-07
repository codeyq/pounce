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
const KEYS: &[&str] = &["format", "within", "quality", "space", "name", "metadata", "location", "artist", "copyright", "sharpen", "sharpness", "watermark", "watermark_position", "watermark_size", "watermark_opacity", "folder", "hdr"];
/// Presets that are always there.
const BUILT_IN: [(&str, &str, &str, &str); 4] = [
    ("full", "Full size", "原尺寸", r#"{"format": "jpeg", "quality": 0.95, "space": "srgb"}"#),
    ("web", "For the web, 2048 px", "网页 2048 像素", r#"{"format": "jpeg", "quality": 0.85, "space": "srgb", "within": {"long": 2048}, "sharpen": "screen", "metadata": "all"}"#),
    ("small", "Small, 1200 px", "小图 1200 像素", r#"{"format": "jpeg", "quality": 0.8, "space": "srgb", "within": {"long": 1200}, "sharpen": "screen", "metadata": "none"}"#),
    ("print", "For printing, 16 bit", "打印 16 位", r#"{"format": "tiff", "space": "adobe-rgb", "sharpen": "paper"}"#),
];

// ------------------------------------------------------------------ the picture
/// Detail of the lightness that is finer than this many pixels is made stronger.
fn sharper(i: &mut pn_media::Image, sigma: f32, amount: f32) {
    let (w, h) = (i.w as usize, i.h as usize);
    if amount <= 0.0 || w < 3 || h < 3 {
        return;
    }
    let y: Vec<f32> = i.px.par_iter().map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).collect();
    let r = (sigma * 3.0).ceil() as isize;
    let k: Vec<f32> = (-r..=r).map(|x| (-(x * x) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = k.iter().sum();
    let at = |n: usize, x: isize| x.clamp(0, n as isize - 1) as usize;
    let mut a = vec![0f32; w * h];
    a.par_chunks_mut(w).enumerate().for_each(|(row, o)| (0..w).for_each(|x| o[x] = (-r..=r).zip(&k).map(|(d, k)| y[row * w + at(w, x as isize + d)] * k).sum::<f32>() / sum));
    let mut b = vec![0f32; w * h];
    b.par_chunks_mut(w).enumerate().for_each(|(row, o)| (0..w).for_each(|x| o[x] = (-r..=r).zip(&k).map(|(d, k)| a[at(h, row as isize + d) * w + x] * k).sum::<f32>() / sum));
    // (what is flat stays to the bit: the sum of the weights is not quite 1)
    i.px.par_iter_mut().zip(&y).zip(&b).filter(|((_, y), b)| (*y - *b).abs() > 1e-6).for_each(|((p, y), b)| (0..3).for_each(|c| p[c] += (y - b) * amount))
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
/// The marks of a render over a photo, as large against it as against a film.
fn marked(app: &App, p: &ProjectRef, i: &mut pn_media::Image, album: &SequenceRef, c: &Clip, set: &ExportSettings) -> Result<()> {
    let Some(marks) = unread(p, album, c, set)? else { return Ok(()) };
    let t = moment(album, c);
    let mut q = Project::clone(p);
    let first = q.next_id;
    let media = marks.media(first);
    let free = first + media.len() as u64;
    let clips = marks.clips(p, album, t, (i.w, i.h), free + 1, first);
    let n = clips.len() as u64;
    media.into_iter().for_each(|m| drop(q.media.insert(m.id, Arc::new(m))));
    let mut s = Sequence { id: free, rate: album.rate, width: i.w, height: i.h, ..Default::default() };
    s.video = clips.into_iter().enumerate().map(|(k, c)| Arc::new(Track { id: free + 1 + n + k as u64, clips: vec![Arc::new(c)], ..Default::default() })).collect();
    q.next_id = free + 2 + 2 * n;
    let s = Arc::new(s);
    q.sequences.insert(s.id, s.clone());
    let q = Arc::new(q);
    let o = RenderOpts { quality: Quality::High, exact: true, transparent: true, output: Some(i.color_space.clone()), ..RenderOpts::new(i.w, i.h) };
    let w = i.w as usize;
    // (what is transparent comes multiplied)
    let part = [0, 0, i.w, i.h];
    app.engine.picture_rows(&Plan::build(&q, &s, album.rate.snap_down(t), &o), pn_gpu::fmt::RGBA32F, part, &mut |from, over| {
        i.px[from * w..from * w + over.len()].par_iter_mut().zip(over).for_each(|(p, m)| (0..3).for_each(|c| p[c] = p[c] * (1.0 - m[3]) + m[c]))
    })?;
    Ok(())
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
    mark(a).map(drop)
}
/// Nothing is done to a picture after it was developed, but for its size.
pub(super) fn is_plain(a: &Args) -> Result<bool> {
    Ok(!matches!(a.str("sharpen"), Some("screen" | "paper")) && mark(a)?.is_none())
}
pub(super) fn finish(app: &App, p: &ProjectRef, i: &mut pn_media::Image, album: &SequenceRef, c: &Clip, a: &Args) -> Result<()> {
    let k = a.f64("sharpness").unwrap_or(50.0) as f32 / 50.0;
    // ink spreads: paper takes more, and wider
    match a.str("sharpen") {
        Some("screen") => sharper(i, 0.6, 0.5 * k),
        Some("paper") => sharper(i, 1.1, 0.9 * k),
        _ => {}
    }
    match mark(a)? {
        Some(set) => marked(app, p, i, album, c, &set),
        None => Ok(()),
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
        sharper(&mut i, 0.6, 0.5);
        assert_eq!(i.px[2], was[2]);
        assert!(i.px[7][0] < was[7][0] - 0.01 && i.px[8][0] > was[8][0] + 0.01);
        assert!((i.px[8][2] - i.px[8][0] - 0.2).abs() < 1e-5);
    }
}
