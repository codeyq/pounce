//! Frames to look at (`frame_get`) and to keep (`frame_save`): one, or many on a sheet of tiles with their labels and scopes, as a picture or as PDF
//! pages. The pixels of a tile are those of the single frame of its size: labels and scopes stand below it, never in it.
use super::pictures::Pic;
use super::view::{self, centred, key_of};
use super::*;
use crate::there;
use pn_color as pc;
use pn_engine::Engine;
use pn_interchange::report::sheet as pdf;
use pn_media::{Image as Img, ImageFormat};
use pn_render::text_ffi::{Canvas, Face, Typeset};
use pn_render::{Quality, RenderOpts, scopes};

const GAP: u32 = 4;
/// In a picture; in a PDF there are pages.
const TILES: usize = 24;
const PAGED: usize = 240;
const GROUND: [f32; 4] = [0.1, 0.1, 0.1, 1.0];

/// What is shown: a frame of the timeline, before its grade or after it, or one of a media item.
enum Frame {
    At { t: Time, before: bool, tag: &'static str },
    /// Of another state of the project (a version of a grade in use that is not).
    Of(ProjectRef, SequenceRef, Time),
    /// Of the timeline without grades and effects.
    Plain(Time),
    /// The picture of a still.
    Still(std::path::PathBuf),
    Media(Box<MediaItem>, Time),
}
struct Shot {
    frame: Frame,
    /// The label: where it is, what it is.
    label: [String; 2],
}
fn number(a: &Args, k: &str, default: i64, lo: i64, hi: i64) -> Result<i64> {
    let v = a.i64(k).unwrap_or(default);
    ensure!((lo..=hi).contains(&v), "{k}: expected a number from {lo} to {hi}, got {v}");
    Ok(v)
}
/// Evenly spread over a stretch: so many, or one every so often.
fn spread(a: &Args, rate: FrameRate, f: Time, t: Time, most: usize) -> Result<Vec<Time>> {
    ensure!(t > f, "nothing to show: the range is empty");
    let Some(every) = a.dur("every", rate)? else {
        let n = number(a, "count", 12, 1, most as i64)?;
        return Ok((0..n).map(|i| rate.snap_down(f + Time(mul_div((t - f).0, 2 * i + 1, 2 * n))).max(f)).collect());
    };
    ensure!(a.get("count").is_none(), "count or every, not both");
    ensure!(every.0 > 0, "every: a time longer than nothing");
    let n = ((t - f).0 - 1) / every.0 + 1;
    ensure!(
        n <= most as i64,
        "every {:.3} s of {:.3} s makes {n} frames; at most {most}{}: a longer time, or from and to",
        every.secs(),
        (t - f).secs(),
        if most < PAGED { format!(" in a picture ({PAGED} in a PDF)") } else { String::new() }
    );
    Ok((0..n).map(|i| rate.snap_down(f + Time(every.0 * i)).max(f)).collect())
}
fn media_item(p: &Project, id: Id) -> Result<(MediaItem, VideoStream)> {
    let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
    Ok(((**m).clone(), m.info.video.first().cloned().with_context(|| format!("media:{id} has no video"))?))
}
/// Frames of media: one of each, or several of one.
fn of_media(app: &App, a: &Args, most: usize) -> Result<Vec<(Shot, Value)>> {
    let p = app.project();
    let ids: Vec<Id> = a.ids("ids", "media")?;
    ensure!(!ids.is_empty() && ids.len() <= most, "give 1..{most} media ids");
    let items = ids.iter().map(|id| media_item(&p, *id)).collect::<Result<Vec<_>>>()?;
    let at = a
        .list("at")
        .iter()
        .enumerate()
        .map(|(k, x)| {
            let (m, v) = items.get(k).filter(|_| items.len() > 1).unwrap_or(&items[0]);
            let t = parse_dur(x, v.rate).with_context(|| crate::reasons::time("at", x, v.rate, "a time of the media"))?;
            there::of_media(m, x, t)
        })
        .collect::<Result<Vec<_>>>()?;
    let list: Vec<(&(MediaItem, VideoStream), Time)> = if a.op() == "contact_sheet" {
        ensure!(items.len() == 1, "contact_sheet shows one media item over time; op=media shows one frame of each of several");
        let (m, v) = &items[0];
        let r = there::range_of_media(a, m, v.rate)?;
        let (f, t) = (r.0.unwrap_or(Time::ZERO), r.1.unwrap_or(m.info.duration));
        spread(a, v.rate, f, t, most)?.into_iter().map(|t| (&items[0], t)).collect()
    } else if items.len() == 1 && at.len() > 1 {
        ensure!(at.len() <= most, "at most {most} frames per call");
        at.iter().map(|t| (&items[0], *t)).collect()
    } else {
        ensure!(
            at.len() <= 1 || at.len() == items.len(),
            "{} times for {} media items: one for all, or one for each",
            at.len(),
            items.len()
        );
        items.iter().enumerate().map(|(k, i)| (i, at.get(k).or(at.first()).copied().unwrap_or(i.0.info.duration / 2))).collect()
    };
    Ok(list
        .into_iter()
        .enumerate()
        .map(|(k, ((m, _), t))| {
            let s = (t.secs() * 1e3).round() / 1e3;
            let o = json!({"tile": k + 1, "media": mid(m.id), "name": m.name, "at_s": s});
            (
                Shot {
                    frame: Frame::Media(Box::new(m.clone()), t),
                    label: [if m.info.is_still() { format!("{}", k + 1) } else { format!("{} {s} s", k + 1) }, m.name.clone()],
                },
                o,
            )
        })
        .collect())
}
/// Frames of the timeline.
fn of_timeline(app: &App, a: &Args, seq: &SequenceRef, most: usize) -> Result<Vec<(Shot, Value)>> {
    let mut ts = if a.op() == "contact_sheet" {
        let (r, (f, t)) = match a.get("clip") {
            Some(_) => {
                let c = seq.clip(a.clip("clip", app, seq)?).context("clip")?;
                (there::range_of_clip(app, a, seq, c)?, (c.start, c.end()))
            }
            None => (there::range(app, a, seq)?, (Time::ZERO, seq.duration())),
        };
        spread(a, seq.rate, r.0.unwrap_or(f), r.1.unwrap_or(t), most)?.into_iter().map(|t| there::inside(seq, t)).collect::<Result<Vec<_>>>()?
    } else {
        view::times(app, a, seq)?.into_iter().map(|x| x.0).collect()
    };
    if ts.is_empty() {
        ts.push(app.playhead(seq))
    }
    let pairs = a.op() == "before_after";
    ensure!(ts.len() <= most, "at most {most} frames per call");
    let mut out = vec![];
    for (i, t) in ts.iter().enumerate() {
        let clips: Vec<String> = seq
            .video
            .iter()
            .rev()
            .filter_map(|tr| tr.at(*t).map(|x| format!("{} clip:{} {}", seq.track_label(tr.id), x.1.id, x.1.name)))
            .collect();
        let name =
            seq.video.iter().rev().find_map(|tr| tr.at(*t).map(|x| format!("{} {}", seq.track_label(tr.id), x.1.name))).unwrap_or_default();
        let o = json!({"tile": i + 1, "at": time_json(seq, *t), "clips": clips});
        for tag in if pairs { &["before", "after"][..] } else { &[""] } {
            let what = if pairs { format!("{tag} {name}") } else { name.clone() };
            out.push((
                Shot { frame: Frame::At { t: *t, before: *tag == "before", tag }, label: [format!("{} {}", i + 1, tc(seq, *t)), what] },
                o.clone(),
            ))
        }
    }
    Ok(out)
}
/// The pictures that are compared (`crate::tiles`). The one in use, or the first, is what is seen now.
fn compared(app: &App, a: &Args, seq: &SequenceRef, most: usize) -> Result<Vec<(Shot, Value)>> {
    use crate::tiles::{self, Of, What, With};
    let p = app.project();
    let id = match a.get("clip") {
        Some(_) => a.clip("clip", app, seq)?,
        None => {
            let t = app.playhead(seq);
            seq.video.iter().rev().filter(|tr| !tr.muted).find_map(|tr| tr.at(t).map(|x| x.1.id)).context("no clip is under the playhead: name one")?
        }
    };
    let c = seq.clip(id).cloned().context("no such clip")?;
    ensure!(seq.video.iter().any(|t| t.index_of(id).is_some()), "clip:{id} is sound: it has no picture to compare");
    let name = a.str("with").unwrap_or("versions");
    let with = With::of(name).with_context(|| format!("with is versions, stills, clips, neighbours or reference, not {name}"))?;
    ensure!(a.get("clips").is_none() || with == With::Clips, "clips are for with=clips");
    ensure!(a.get("ids").is_none() || with == With::Stills, "ids are for with=stills: still:3");
    ensure!(a.get("reference").is_none() || with == With::Reference, "reference is for with=reference");
    ensure!(a.get("at").is_none() || !matches!(with, With::Clips | With::Neighbours), "clips are shown at their middle: at is for versions, stills and a reference");
    let read = |x: &Value| there::inside(seq, parse_time(x, app, seq).with_context(|| crate::reasons::time("at", x, seq.rate, "a time"))?);
    let ts = a.list("at").iter().map(read).collect::<Result<Vec<_>>>()?;
    ensure!(a.get("at").is_none() || ts.len() == 1, "at is one time");
    let t = ts.first().copied().unwrap_or_else(|| tiles::middle(seq, &c));
    let list = match with {
        With::Versions => tiles::versions(&p, seq, &c, t)?,
        With::Stills => {
            ensure!(a.get("ids").is_none() || !a.list("ids").is_empty(), "ids is an empty list; without it every still is meant");
            let one = |v: &Value| v.as_u64().or(v.as_str().and_then(|s| s.strip_prefix("still:").unwrap_or(s).parse().ok())).with_context(|| format!("ids: {v} is no still (still:3)"));
            let ids: Vec<Id> = a.list("ids").iter().map(one).collect::<Result<_>>()?;
            tiles::stills(&p, &c, t, &ids)?
        }
        With::Clips => tiles::clips(seq, &c, t, &a.need_clips("clips", app, seq)?)?,
        With::Neighbours => tiles::neighbours(seq, &c, t)?,
        With::Reference => tiles::reference(&p, seq, &c, t, a.str("reference"))?,
    };
    ensure!(list.len() <= most, "at most {most} pictures per call; there are {}", list.len());
    let mut out = vec![];
    for (i, x) in list.into_iter().enumerate() {
        let mut about = json!({"tile": i + 1, "name": x.name, "current": x.current});
        match x.what {
            What::Version { index, shared } => {
                about["clip"] = json!(cid(id));
                about["version"] = about["name"].take();
                match shared {
                    true => about["shared"] = json!(true),
                    false => about["index"] = json!(index),
                }
            }
            What::Still(k) => about["still"] = json!(format!("still:{k}")),
            What::Clip(k) => about["clip"] = json!(cid(k)),
            What::Plain => about["clip"] = json!(cid(id)),
        }
        if let Some(o) = about.as_object_mut() {
            o.retain(|_, v| !v.is_null())
        }
        let frame = match x.of {
            Of::Now => Frame::At { t: x.t, before: false, tag: "" },
            Of::Plain => Frame::Plain(x.t),
            Of::State(q) => {
                let s = q.seq(seq.id).cloned().context("timeline")?;
                Frame::Of(q, s, x.t)
            }
            Of::File(f) => Frame::Still(f),
        };
        let label = match &frame {
            Frame::Still(_) => [x.name, String::new()],
            _ => {
                about["at"] = time_json(seq, x.t);
                [format!("{}{}", x.name, if x.current { " *" } else { "" }), tc(seq, x.t)]
            }
        };
        out.push((Shot { frame, label }, about))
    }
    Ok(out)
}
/// A picture of every clip that a filter keeps (the graded ones), at a frame of each: first, middle, last, a time in it, a share of it.
fn lightbox(app: &App, a: &Args, seq: &SequenceRef, most: usize) -> Result<(Vec<(Shot, Value)>, usize)> {
    let p = app.project();
    let filter = crate::strip::Filter::of(a.str("filter").unwrap_or("graded"))?;
    let order = match a.str("order").unwrap_or("record") {
        "source" => crate::strip::Order::Source,
        _ => crate::strip::Order::Record,
    };
    let (shots, total) = crate::strip::shots(&p, seq, &filter, order);
    let place = a.str("frame").unwrap_or("middle").trim().to_string();
    let at = |c: &Clip| crate::tiles::frame_of(seq, c, &place);
    let skip = a.i64("offset").unwrap_or(0) as usize;
    let kept = shots.len();
    ensure!(kept > 0, "no clip of '{}' is kept by this filter ({} clips)", seq.name, total);
    ensure!(skip < kept, "offset {skip}: the filter keeps {kept} clips");
    let mut out = vec![];
    for s in shots.iter().skip(skip).take(most) {
        let c = &s.clip;
        let t = at(c)?;
        out.push((
            Shot { frame: Frame::At { t, before: false, tag: "" }, label: [format!("{} {}", s.number, tc(seq, t)), c.name.to_string()] },
            json!({"tile": out.len() + 1, "clip": cid(c.id), "number": s.number, "at": time_json(seq, t), "graded": crate::strip::graded(c)}),
        ))
    }
    if skip + out.len() < kept {
        crate::value::warn(format!("{} of the {kept} clips that the filter keeps are shown: offset={} goes on{}", out.len(), skip + out.len(), if most < PAGED { format!(", a .pdf (frame_save) holds {PAGED}") } else { String::new() }))
    }
    Ok((out, kept))
}
/// The largest picture of a shape in a cell: its height follows from its width, so that it is the same wherever it stands.
fn whole_in(cell: (u32, u32), shape: f64) -> (u32, u32) {
    let w = ((cell.0 as f64).min(cell.1 as f64 * shape) as u32 & !1).max(2);
    (w, ((w as f64 / shape).round() as u32 & !1).clamp(2, cell.1.max(2)))
}
/// How the tiles lie: every cell has room for a picture, and below it for a label and scopes.
struct Layout {
    cols: usize,
    cell: (u32, u32),
    label: u32,
    strip: u32,
}
impl Layout {
    fn place(&self, i: usize) -> (u32, u32) {
        ((i % self.cols) as u32 * (self.cell.0 + GAP), (i / self.cols) as u32 * (self.cell.1 + self.label + self.strip + GAP))
    }
    fn size(&self, n: usize) -> (u32, u32) {
        let (cols, rows) = (self.cols.min(n).max(1) as u32, n.div_ceil(self.cols).max(1) as u32);
        (self.cell.0 * cols + GAP * (cols - 1), (self.cell.1 + self.label + self.strip) * rows + GAP * (rows - 1))
    }
}
/// By how much a picture has to be made smaller so that a model reads it whole: what has a longer side, or more tokens (width x height / 750), is
/// scaled down before it is looked at, and paid for.
fn too_much(size: (u32, u32)) -> f64 {
    const LONGEST: f64 = 1568.0;
    const TOKENS: f64 = 1600.0;
    let (w, h) = (size.0.max(1) as f64, size.1.max(1) as f64);
    (LONGEST / w.max(h)).min((TOKENS * 750.0 / (w * h)).sqrt())
}
fn columns(a: &Args, n: usize, pairs: bool) -> Result<usize> {
    let cols = match a.get("cols") {
        Some(_) => number(a, "cols", 0, 1, 12)? as usize,
        None if n == 1 => 1,
        None if pairs || n <= 4 => 2,
        None if n <= 9 => 3,
        None => 4,
    };
    ensure!(!pairs || cols.is_multiple_of(2), "before and after stand side by side: cols is even");
    Ok(cols.min(n.max(1)))
}
/// What is drawn in sRGB, in the code values of the sheet.
fn into_space(i: &mut Img, id: &str) {
    let (from, to) = (pc::space("srgb"), pc::space(id));
    if from == to {
        return;
    }
    let mut known: std::collections::HashMap<[u32; 3], [f32; 3]> = Default::default();
    for p in &mut i.px {
        let c = *known
            .entry([p[0].to_bits(), p[1].to_bits(), p[2].to_bits()])
            .or_insert_with(|| from.convert(to, [p[0], p[1], p[2]].map(|v| v as f64)).map(|v| v as f32));
        p[..3].copy_from_slice(&c)
    }
    i.color_space = id.into()
}
/// One line of text, cut off with "…" where it does not fit.
fn fitted(s: &str, face: &Face, w: f32) -> String {
    let wide = |s: &str| {
        let t = Typeset::new(s, face, &[], "", true);
        t.line(0..t.len16).width
    };
    if wide(s) <= w {
        return s.into();
    }
    let c: Vec<char> = s.chars().collect();
    let cut = |n: usize| c[..n].iter().collect::<String>().trim_end().to_string() + "…";
    // the longest that fits
    let (mut lo, mut hi) = (0, c.len());
    while lo < hi {
        let m = (lo + hi).div_ceil(2);
        if wide(&cut(m)) <= w { lo = m } else { hi = m - 1 }
    }
    cut(lo)
}
/// How long the pictures of a sheet are waited for, all together, where they come late: clients give up on a call after a minute.
const IN_TIME: std::time::Duration = std::time::Duration::from_secs(45);
/// A picture, asked for again as long as it is late and there is time; one that stays late is a field that says so.
fn in_time(until: std::time::Instant, cancelled: &dyn Fn() -> bool, make: &mut dyn FnMut() -> Result<Pic>) -> Result<Pic> {
    let mut pic = make()?;
    while pic.late() && std::time::Instant::now() < until && !cancelled() {
        pic = make()?
    }
    if pic.late() {
        pic.stood_for()
    }
    Ok(pic)
}
/// The label of a tile: the number and the time strong, the name after them.
fn caption(label: &[String; 2], why: Option<&str>, w: u32, h: u32) -> Img {
    let size = h as f32 * 0.6;
    let mut c = Canvas::new(w, h, GROUND);
    let (pad, base) = (size * 0.3, h as f32 * 0.5 + size * 0.36);
    c.draw(|p| {
        let strong = Face::ui(600, size);
        let room = w as f32 - pad;
        let at = pad + p.text(&fitted(&label[0], &strong, room - pad), pad, base, &strong, [0.92, 0.92, 0.92, 1.0], 0.0) + size * 0.6;
        let (text, colour) = match why {
            Some(w) => (format!("no picture: {w}"), [1.0, 0.55, 0.45, 1.0]),
            None => (label[1].clone(), [0.65, 0.65, 0.65, 1.0]),
        };
        let plain = Face::ui(400, size);
        if room - at > size * 2.0 {
            p.text(&fitted(&text, &plain, room - at), at, base, &plain, colour, 0.0);
        }
    });
    c.image()
}
/// The scopes of a picture; of one that is not there, the word for why.
fn scope_strip(app: &App, pic: &Pic, w: u32, h: u32) -> Result<Img> {
    if let Some(word) = pic.word() {
        let size = (h as f32 * 0.22).clamp(8.0, 24.0);
        let mut c = Canvas::new(w, h, GROUND);
        c.draw(|p| {
            p.text(
                &format!("no picture: {word}"),
                w as f32 / 2.0,
                h as f32 / 2.0 + size * 0.36,
                &Face::ui(400, size),
                [0.65, 0.65, 0.65, 1.0],
                0.5,
            );
        });
        return Ok(c.image());
    }
    scopes::strip(&pn_gpu::gpu().background, &pic.image, app.project().color_shown().peak_nits, w, h)
}
/// The codes that a file of 8 bits has for these pixels, wherever they come to lie in it.
fn codes(i: &mut Img) {
    for (y, row) in i.px.chunks_mut((i.w as usize).max(1)).enumerate() {
        let noise = pc::dither::Row::of(y);
        for (x, p) in row.iter_mut().enumerate() {
            for (c, v) in p[..3].iter_mut().enumerate() {
                *v = noise.quantize(*v, 255.0, x, c) / 255.0
            }
        }
    }
}
fn blit(sheet: &mut Img, i: &Img, x: u32, y: u32) {
    let n = i.w as usize;
    for r in 0..i.h {
        let (d, s) = (((y + r) * sheet.w + x) as usize, (r * i.w) as usize);
        sheet.px[d..d + n].copy_from_slice(&i.px[s..s + n])
    }
}
pub(super) fn file_format(path: &std::path::Path) -> ImageFormat {
    match file_ext(&path.to_string_lossy()).as_str() {
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "tif" | "tiff" => ImageFormat::Tiff16,
        "exr" => ImageFormat::Exr,
        "dpx" => ImageFormat::Dpx10,
        "heic" => ImageFormat::Heic,
        _ => ImageFormat::Png16,
    }
}
/// Eight bits for a page. What has no profile (HDR) becomes sRGB: white at 203 nits, what is brighter is white.
fn pixels(mut i: Img, profiles: &mut std::collections::HashMap<String, Option<Arc<Vec<u8>>>>) -> (pdf::Pixels, bool) {
    let mut profile = profiles.entry(i.color_space.clone()).or_insert_with(|| pn_media::icc_profile(&i.color_space).map(Arc::new)).clone();
    let changed = profile.is_none();
    if changed {
        let (from, to) = (pc::space(&i.color_space), pc::space("srgb"));
        for p in &mut i.px {
            let v = [p[0], p[1], p[2]].map(|v| from.tf.decode(v as f64));
            let v = if from.tf == pc::Transfer::Hlg { pc::hlg_light(v, from.gamut.luma()).map(|n| n / pc::HDR_WHITE_NITS) } else { v };
            let v = from.gamut.to(to.gamut).apply(v).map(|x| to.tf.encode(x.clamp(0.0, 1.0)) as f32);
            p[..3].copy_from_slice(&v)
        }
        codes(&mut i);
        i.color_space = "srgb".into();
        profile = profiles.entry("srgb".into()).or_insert_with(|| pn_media::icc_profile("srgb").map(Arc::new)).clone();
    }
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [p[0], p[1], p[2]]).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    (pdf::Pixels { width: i.w, height: i.h, zlib: Arc::new(pn_media::zlib(&rgb)), profile, inks: 0 }, changed)
}
/// A file of floating numbers, which holds codes beyond those of a log's signal.
pub(super) fn exr(path: Option<&str>) -> bool {
    path.is_some_and(|p| file_format(std::path::Path::new(p)) == ImageFormat::Exr)
}
fn opts(a: &Args, w: u32, h: u32) -> RenderOpts {
    // the same picture whether it stands alone or on a sheet
    RenderOpts { exact: true, beyond: exr(a.str("path")), ..view::opts(a, w, h) }
}
/// Where the pages of a PDF are going: the sheet so far.
struct Pages {
    sheet: pdf::Sheet,
    profiles: std::collections::HashMap<String, Option<Arc<Vec<u8>>>>,
    changed: bool,
}
fn there(s: &Result<SequenceRef>) -> Result<&SequenceRef> {
    s.as_ref().map_err(|e| anyhow!("{e:#}"))
}
/// A key that is asked for and cannot be seen.
fn unseen_key(app: &App, a: &Args, seq: &Sequence, ts: &[Time]) {
    let Some(params::Target::Node(id, _)) = a.str("key").and_then(|k| params::resolve(app, seq, k).ok()) else { return };
    for t in ts.iter().copied() {
        let at = |c: &Clip| c.start <= t && t < c.end();
        match seq.video.iter().enumerate().find_map(|(i, tr)| Some((i, tr.clips.iter().find(|c| c.id == id && at(c))?))) {
            None if seq.clip(id).is_some() => crate::value::warn(format!("key: clip:{id} is not there at {}: its key is not in the picture", tc(seq, t))),
            None => (),
            Some((i, _)) => {
                let over: Vec<String> = seq.video[i + 1..].iter().filter(|tr| !tr.muted).flat_map(|tr| &tr.clips).filter(|c| c.enabled && at(c)).map(|c| format!("clip:{} {}", c.id, c.name)).collect();
                if !over.is_empty() {
                    crate::value::warn(format!("key: {} over clip:{id} at {}: the key is seen where nothing covers it", over.join(", "), tc(seq, t)))
                }
            }
        }
    }
}
/// `frame_get`, which only looks. The one way from here to a movie (`clip`).
pub(super) fn run(app: &App, ctx: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "clip" => super::story::preview::run(app, ctx, a),
        "pixel" => super::pixel::run(app, a),
        _ => tiles(app, ctx, a, None),
    }
}
// `frame_sheet` and `frame_save` have entries of their own, with their operations and nothing else. Whatever they are asked for, by whom and however far the
// check of the arguments let it come, no way leads from these two to a movie, and from the first none to a file. The harness lets both through for that.
/// `frame_sheet`.
pub(super) fn compare(app: &App, ctx: &Ctx, a: &Args) -> Result<Out> {
    ensure!(matches!(a.op(), "compare" | "lightbox"), "frame_sheet takes op=compare or op=lightbox; frame_get shows frames and clips");
    ensure!(a.get("path").is_none(), "frame_sheet only looks; frame_save writes the picture to 'path'");
    tiles(app, ctx, a, None)
}
/// `frame_save`.
pub(super) fn save(app: &App, ctx: &Ctx, a: &Args) -> Result<Out> {
    ensure!(
        matches!(a.op(), "frame" | "grid" | "before_after" | "compare" | "lightbox" | "contact_sheet" | "media"),
        "frame_save takes op=frame, grid, before_after, compare, lightbox, contact_sheet or media; frame_get shows clips and pixels"
    );
    let path = abs_path(a.need("path")?);
    tiles(app, ctx, a, Some(path))
}
/// One picture, or many on a sheet; written to `path` where one is given.
fn tiles(app: &App, ctx: &Ctx, a: &Args, path: Option<std::path::PathBuf>) -> Result<Out> {
    if frame_own::asked(a) {
        return frame_own::run(app, a, path);
    }
    let mut width = number(a, "width", 1280, 64, 4096)? as u32;
    let paged = path.as_ref().is_some_and(|p| file_ext(&p.to_string_lossy()) == "pdf");
    let most = if paged { PAGED } else { TILES };
    let media = a.op() == "media" || (a.op() == "contact_sheet" && a.get("ids").is_some());
    let seq = app.seq(a);
    if !media {
        view::set_key(key_of(app, a, there(&seq)?)?);
    }
    let _done = view::Unset;
    // what `before` is without: a node, else every grade
    let without: Option<(ProjectRef, SequenceRef)> = match a.str("node") {
        Some(n) => {
            let s = there(&seq)?;
            let params::Target::Node(owner, node) = params::resolve(app, s, n)? else { bail!("node is the address of a node: node:<clip>/<node>") };
            let p = std::sync::Arc::new(pn_model::edit::without_node(&app.project(), s.id, owner, node)?);
            let s = p.seq(s.id).cloned().context("timeline")?;
            Some((p, s))
        }
        None => None,
    };
    let mut kept = None;
    let list = match a.op() {
        "compare" => compared(app, a, there(&seq)?, most)?,
        "lightbox" => {
            let (l, n) = lightbox(app, a, there(&seq)?, most)?;
            kept = Some(n);
            l
        }
        _ if media => of_media(app, a, most)?,
        _ => of_timeline(app, a, there(&seq)?, most)?,
    };
    let n = list.len();
    let times: Vec<Time> = list.iter().filter_map(|s| if let Frame::At { t, .. } = s.0.frame { Some(t) } else { None }).collect();
    if let (false, Ok(seq)) = (media, &seq) {
        unseen_key(app, a, seq, &times)
    }
    // one frame is written at full size; several are a sheet, written as it is shown
    if let (Some(path), "frame", 1, false) = (&path, a.op(), n, paged) {
        let seq = seq?;
        let Frame::At { t, .. } = list[0].0.frame else { bail!("a frame of the timeline") };
        let pic: Pic = view::shot_for_file(app, &seq, t, &RenderOpts { quality: Quality::High, ..opts(a, seq.width, seq.height) })?.into();
        pic.whole()?;
        pic.drawn()?;
        let b = pn_media::encode_image(&pic.image, file_format(path), 0.95)?;
        crate::makers::frames_of(app, &seq, &[t], || crate::files::put(app, a, path, &b))?;
        let mut v = json!({"path": path, "size": [pic.image.w, pic.image.h], "at": time_json(&seq, t), "timeline": format!("timeline:{}", seq.id)});
        pic.told(&mut v);
        return Ok(view::warned(v, pic.warnings).into());
    }
    let pairs = a.op() == "before_after";
    let mut cols = columns(a, n, pairs)?;
    let shape = |f: &Frame| match f {
        Frame::Media(m, _) => m.info.video.first().map_or(1.0, |v| v.width.max(1) as f64 / v.height.max(1) as f64),
        _ => seq.as_ref().map_or(1.0, |s| s.width.max(1) as f64 / s.height.max(1) as f64),
    };
    let with_scopes = a.bool("scopes").unwrap_or(false);
    let laid = |width: u32, cols: usize| -> Result<Layout> {
        let cell = if media && n == 1 {
            // as it stands among others, without a border
            whole_in((width, u32::MAX), shape(&list[0].0.frame))
        } else if media {
            view::cell(width / cols as u32, &list.iter().map(|s| shape(&s.0.frame)).collect::<Vec<_>>())
        } else {
            Engine::fit_size(there(&seq)?, width / cols as u32, 4096)
        };
        let strip = if with_scopes { cell.0 * 9 / 40 } else { 0 };
        ensure!(
            !with_scopes || scopes::strip_places(cell.0, strip).is_some(),
            "tiles of {} pixels are too small for scopes: fewer columns, or more width",
            cell.0
        );
        Ok(Layout { cols, cell, label: if n > 1 { (cell.0 / 16).clamp(14, 44) } else { 0 }, strip })
    };
    let mut lay = laid(width, cols)?;
    // nobody asked for a size, and nothing is written: as large as a model reads whole, in the columns that leave the tiles largest
    if a.get("width").is_none() && path.is_none() && too_much(lay.size(n)) < 1.0 {
        let choices: Vec<usize> = if a.get("cols").is_some() { vec![cols] } else { (cols..=12.min(n)).filter(|c| !pairs || c.is_multiple_of(2)).collect() };
        let fit = |cols: usize| {
            let (mut w, mut l) = (width, laid(width, cols).ok()?);
            for _ in 0..40 {
                let k = too_much(l.size(n));
                if k >= 1.0 {
                    return Some((l, w));
                }
                w = ((w as f64 * k) as u32).min(w - 1).max(64);
                l = laid(w, cols).ok()?;
            }
            Some((l, w))
        };
        let area = |l: &Layout| l.cell.0 as u64 * l.cell.1 as u64;
        if let Some((l, w)) = choices.into_iter().filter_map(fit).reduce(|x, y| if area(&y.0) > area(&x.0) { y } else { x }) {
            (cols, width, lay) = (l.cols, w, l);
        }
    }
    let _ = width;
    let (cell, strip) = (lay.cell, lay.strip);
    let (sw, sh) = lay.size(n);
    ensure!(paged || (sw <= 16384 && sh <= 16384), "{sw}x{sh} is too large a picture: fewer tiles, or less width");
    let language = a.str("language").unwrap_or_default().into();
    let mut pages = paged.then(|| Pages { sheet: pdf::Sheet { cols, language, ..Default::default() }, profiles: Default::default(), changed: false });
    let mut sheet: Option<Img> = None;
    let (mut info, mut warnings): (Vec<Value>, Vec<String>) = (vec![], vec![]);
    // 8 bits are rounded with noise: each tile with its own, or it would not be the single frame
    let eight = path.as_ref().is_none_or(|p| file_format(p) == ImageFormat::Jpeg) || paged;
    // a picture that is late is asked for again while the call has time
    let until = std::time::Instant::now() + IN_TIME;
    for (i, (shot, mut about)) in list.into_iter().enumerate() {
        ensure!(!(ctx.cancelled)(), "cancelled");
        (ctx.progress)(i as f64 / n as f64, "rendering");
        let mut pic = in_time(until, ctx.cancelled, &mut || Ok(match &shot.frame {
            Frame::At { t, before: true, .. } if without.is_some() => {
                let (p, s) = without.as_ref().context("node")?;
                Pic::of(app, p, s, *t, &opts(a, cell.0, cell.1))?
            }
            Frame::At { t, before, .. } => Pic::at(
                app,
                there(&seq)?,
                *t,
                &RenderOpts { bypass_grades: *before || a.bool("bypass_grades").unwrap_or(false), ..opts(a, cell.0, cell.1) },
            )?,
            Frame::Of(p, s, t) => Pic::of(app, p, s, *t, &opts(a, cell.0, cell.1))?,
            Frame::Plain(t) => Pic::at(app, there(&seq)?, *t, &RenderOpts { bypass_grades: true, bypass_fx: true, ..opts(a, cell.0, cell.1) })?,
            Frame::Still(f) => Pic::of_file(f, cell)?,
            Frame::Media(m, t) => {
                let (w, h) = if n == 1 { cell } else { whole_in(cell, shape(&shot.frame)) };
                Pic::of_media(app, m, *t, &opts(a, w, h))?
            }
        }))?;
        warnings.append(&mut pic.warnings);
        warnings.extend(pic.whole().err().map(|e| e.to_string()));
        if path.is_some() {
            pic.drawn()?
        }
        let (x, y) = lay.place(i);
        let whole = [x, y, cell.0, cell.1];
        let own = [x + (cell.0 - pic.image.w) / 2, y + (cell.1 - pic.image.h) / 2, pic.image.w, pic.image.h];
        let tag = match shot.frame {
            Frame::At { tag, .. } => tag,
            _ => "",
        };
        if tag == "before" {
            info.push(json!({"before_box": own}))
        } else {
            // of the graded picture; the field that stands for a missing one has no numbers
            if a.bool("stats").unwrap_or(false) && pic.whole().is_ok() {
                about["stats"] = view::stats_json(&view::stats_of(app, &pic.image)?, false)
            }
            pic.told(&mut about);
            if n > 1 || media || with_scopes {
                about["box"] = json!(if media { whole } else { own })
            }
            if media && own != whole {
                about["picture"] = json!(own)
            }
            if tag == "after" {
                let b = info.pop().unwrap_or_default();
                about["before_box"] = b["before_box"].clone()
            }
            info.push(about)
        }
        let below = if with_scopes { Some(scope_strip(app, &pic, cell.0, strip)?) } else { None };
        let word = pic.word();
        if eight {
            codes(&mut pic.image)
        }
        if let Some(p) = &mut pages {
            let mut label = shot.label.to_vec();
            if let Some(w) = word {
                label[1] = format!("no picture: {w}")
            }
            let (picture, changed) = pixels(pic.image, &mut p.profiles);
            p.changed |= changed;
            let below = below.map(|b| pixels(b, &mut p.profiles).0);
            p.sheet.tiles.push(pdf::Tile { picture, label, below, alone: false });
            continue;
        }
        let id = pic.image.color_space.clone();
        let s = sheet.get_or_insert_with(|| Img { w: sw, h: sh, px: vec![GROUND; sw as usize * sh as usize], color_space: id.clone() });
        blit(s, &centred(pic.image, cell), x, y);
        if lay.label > 0 {
            let mut c = caption(&shot.label, word.as_deref(), cell.0, lay.label);
            into_space(&mut c, &id);
            if eight {
                codes(&mut c)
            }
            blit(s, &c, x, y + cell.1)
        }
        if let Some(mut b) = below {
            into_space(&mut b, &id);
            if eight {
                codes(&mut b)
            }
            blit(s, &b, x, y + cell.1 + lay.label)
        }
    }
    let key = if media { "tiles" } else { "frames" };
    let split = a.op() == "compare" && a.str("layout") == Some("split");
    if let (Some(mut p), Some(path)) = (pages, &path) {
        (p.sheet.title, p.sheet.about) = about_sheet(app, media, seq.as_ref().ok(), n);
        crate::files::put(app, a, path, &pdf::write(&p.sheet)?)?;
        // where the tiles are is in the pages
        info.iter_mut()
            .filter_map(Value::as_object_mut)
            .for_each(|o| o.retain(|k, _| !["box", "before_box", "picture"].contains(&k.as_str())));
        let mut o = json!({"path": path, key: info, "tile_size": [cell.0, cell.1]});
        of_timeline_told(&mut o, seq.as_ref().ok().filter(|_| !media));
        if p.changed {
            o["colors"] = json!("sRGB: white is 203 nits, what is brighter is white")
        }
        return Ok(view::warned(o, warnings).into());
    }
    let img = sheet.context("no frames")?;
    let img = if split { strips(&img, &lay, n, &mut info) } else { img };
    let mut o = json!({key: info, "size": [img.w, img.h]});
    if let Some(k) = kept {
        o["kept"] = json!(k)
    }
    of_timeline_told(&mut o, seq.as_ref().ok().filter(|_| !media));
    if split {
        o["layout"] = json!("one picture: every part of it, from left to right, is that part of one of the pictures (strip: from x to x)")
    } else if n > 1 {
        o["layout"] = json!(format!(
            "{cols} columns, reading order{}; label below each{}",
            if pairs { ": left before, right after" } else { "" },
            if with_scopes { ", then its scopes (waveform, RGB parade, vectorscope)" } else { "" }
        ))
    }
    if let Some(p) = &path {
        let b = pn_media::encode_image(&img, file_format(p), 0.95)?;
        match &seq {
            Ok(q) if !media => crate::makers::frames_of(app, q, &times, || crate::files::put(app, a, p, &b))?,
            _ => crate::files::put(app, a, p, &b)?,
        }
        o["path"] = json!(p);
        return Ok(view::warned(o, warnings).into());
    }
    Ok(Out { json: view::warned(o, warnings), images: vec![view::pack(&img, a, if media { "media".into() } else { "frame".into() })?] })
}
/// One picture of the size of a tile: each part of its width is that part of one of the pictures.
fn strips(sheet: &Img, lay: &Layout, n: usize, info: &mut [Value]) -> Img {
    let (w, h) = lay.cell;
    let mut out = Img { w, h, px: vec![GROUND; w as usize * h as usize], color_space: sheet.color_space.clone() };
    for i in 0..n {
        let (x0, x1) = (w as usize * i / n, w as usize * (i + 1) / n);
        let (tx, ty) = lay.place(i);
        for y in 0..h as usize {
            let from = (ty as usize + y) * sheet.w as usize + tx as usize;
            out.px[y * w as usize + x0..y * w as usize + x1].copy_from_slice(&sheet.px[from + x0..from + x1]);
        }
        if let Some(o) = info.get_mut(i).and_then(Value::as_object_mut) {
            o.remove("box");
            o.insert("strip".into(), json!([x0, x1]));
        }
    }
    out
}
/// Which timeline the pictures are of.
fn of_timeline_told(o: &mut Value, seq: Option<&SequenceRef>) {
    if let Some(s) = seq {
        o["timeline"] = json!(format!("timeline:{}", s.id))
    }
}
/// The head of the first page.
fn about_sheet(app: &App, media: bool, seq: Option<&SequenceRef>, n: usize) -> (String, Vec<String>) {
    let p = app.project();
    let own = seq.map_or_else(|| p.color.output.clone(), |s| p.color_of(s).output.clone());
    let out = pc::find_space(&own).map_or(own.clone(), |d| d.name.to_string());
    match seq.filter(|_| !media) {
        Some(s) => (
            s.name.clone(),
            vec![format!(
                "{n} pictures, {}x{}, {} fps, {} to {}, {out}",
                s.width,
                s.height,
                s.rate,
                tc(s, Time::ZERO),
                tc(s, s.duration())
            )],
        ),
        None => (p.name.clone(), vec![format!("{n} pictures of media, {out}")]),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_picture_in_a_cell_is_the_single_one_of_its_width() {
        for cell in [(400, 378), (320, 180), (64, 64), (1278, 378), (200, 900), (322, 4)] {
            for shape in [16.0 / 9.0, 9.0 / 16.0, 0.625, 1.0, 2.39, 4.0, 0.25, 1.85, 1440.0 / 1080.0] {
                let (w, h) = whole_in(cell, shape);
                assert!(w >= 2 && h >= 2 && w <= cell.0 && h <= cell.1, "{cell:?} {shape}: {w}x{h}");
                // a sliver is no picture
                assert!(w == 2 || whole_in((w, u32::MAX), shape) == (w, h), "{cell:?} {shape}");
            }
        }
    }
    /// A tile whose media come late is asked for again while the call has time, and the picture that came is shown; one that never comes is a field with
    /// words, not black passed off as the picture (feedback of a film edited over MCP: "no picture: late" under a black tile).
    #[test]
    fn a_late_tile_is_waited_for_or_says_so() {
        let mut asked = 0;
        let later = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let pic = in_time(later, &|| false, &mut || {
            asked += 1;
            Ok(if asked < 3 { Pic::plain(64, 36, 0.0, Some("late")) } else { Pic::plain(64, 36, 0.5, None) })
        })
        .unwrap();
        assert_eq!((asked, pic.late(), pic.image.px[0][0]), (3, false, 0.5), "the picture that came at last is shown");
        // no time left: one look, and a field that says it
        let (mut asked, now) = (0, std::time::Instant::now());
        let pic = in_time(now, &|| false, &mut || {
            asked += 1;
            Ok(Pic::plain(64, 36, 0.0, Some("late")))
        })
        .unwrap();
        let light: Vec<f32> = pic.image.px.iter().map(|p| p[0] + p[1] + p[2]).collect();
        let (dark, most) = (light.iter().filter(|v| **v < 0.02).count(), light.iter().cloned().fold(0.0, f32::max));
        assert!(asked == 1 && pic.late() && dark < light.len() / 20 && most > 1.5, "a field with words stands there: {asked}, {dark} of {} black, brightest {most}", light.len());
        // what is missing is not waited for: it is not there however long one waits
        let mut asked = 0;
        in_time(later, &|| false, &mut || {
            asked += 1;
            Ok(Pic::plain(64, 36, 0.0, Some("missing")))
        })
        .unwrap();
        assert_eq!(asked, 1);
    }
    #[test]
    fn rows_and_columns() {
        let l = Layout { cols: 3, cell: (100, 56), label: 14, strip: 20 };
        assert_eq!((l.place(0), l.place(2), l.place(3), l.size(7), l.size(2)), ((0, 0), (208, 0), (0, 94), (308, 278), (204, 90)));
    }
}
