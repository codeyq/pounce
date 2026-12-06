use super::*;
use crate::there::inside;
use pn_color as pc;
use pn_engine::{Engine, Picture};
use pn_media::{Image as Img, ImageFormat};
use pn_model::edit as ed;
use pn_render::RenderOpts;
use pn_render::scopes::{ChannelStats, ColorStats, ScopeStats};
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "frame_get", title: "See frames", zh: "取帧", core: true, ro: true, destr: false, idem: true, ops: &["frame", "grid", "before_after", "contact_sheet", "media", "clip", "pixel"],
            desc: "Render images so you can look at the result. op=frame(at | clip, width=1280) ; grid(at:[times] or clips) up to 24 tiles in reading order ; contact_sheet(count=12 | every, from?, to? of the timeline, of a clip or of ids:[one media] in source seconds) evenly spaced ; before_after(at|clips, node?) left ungraded (or without that node), right graded ; media(ids, at seconds?) raw media frames through their default transform (several times of one, one time for all, or one each) ; clip(clip | from, to | ids:[one media] with from, to in source seconds) a stretch inside of a budget: as=strip (default: frames with burnt-in timecode, max_tokens=1200, fps; embed=true adds the sound as MP3, all of it inside of max_bytes) or as=video (a small H.264 movie with sound and timecode, max_bytes; embed=true returns it, else its path) ; pixel(at | clip | ids, xy, radius?, raw?) numbers of one pixel, or the mean of the square of radius around it: what the viewer shows, with raw the source side: what the recording on top there holds (with clip: that one). bypass_grades / raw (camera code values) show earlier stages; key=node:<clip>/<node> shows the matte of a node (qualifier, windows) as grey: white is what it changes. Below each tile of a sheet stands its label, with scopes=true its scopes too (waveform, RGB parade, vectorscope); box: where the pixels of the single frame are. cols sets the columns. frame_save writes files. stats=true adds numeric levels. warnings name what could not be rendered as asked; no_picture: a field stands for media that are not there (it has no numbers and no scopes; fault: missing, not_mounted, forbidden, unreadable, decoder, unavailable), damage: another picture stands in, behind_end: the media ended before.",
            schema: || obj(json!({"at": strs("One or more times."), "clip": st("Clip (middle frame)."), "clips": clips_s(), "ids": strs("Media ids."), "count": int("Tiles for contact_sheet."), "every": dur_s("Between tiles."), "cols": int("Columns."), "scopes": boolean("Scopes below tiles."), "from": time_s(), "to": time_s(), "width": int("Output width in px (grids: total); default 1280, or less: what nobody asked a size for is at most 1568 px and 1600 tokens."), "format": en(&["jpeg", "png"], "Image format."), "bypass_grades": boolean("Without node grades."), "raw": boolean("Camera code values."), "key": st("node:<clip>/<node> whose key is shown."), "crop": json!({"type": "array", "items": {"type": "number", "minimum": 0, "maximum": 1}, "minItems": 4, "maxItems": 4, "description": "op=frame: [x, y, width, height], 0..1 of the frame from its top left: only that part, as wide as width says and never with more points than the timeline has."}), "space": st("op=frame: the space of a display that the picture is in (schema_get kind=spaces; default: the output of the timeline)."), "overlays": json!({"type": "array", "items": {"type": "string", "enum": ["safe", "thirds", "center", "timecode", "gamut_rec709", "gamut_p3", "illegal", "crushed", "clipped"]}, "description": "op=frame: drawn over it; the last five flag pixels and tell how many (flagged_px)."}), "node": st("before_after: node:<clip>/<node> that is left out on the left; frame: the picture as it comes out of it."), "channel": en(frame_own::CHANNELS, "op=frame, also with node=comp:<comp>/<node> of a composition: one channel as grey."), "stats": boolean("Add the numbers of scope_read."), "as": en(&["strip", "video"], "op=clip."), "max_tokens": int("op=clip: budget of a strip (default 1200; tokens_estimate is returned)."), "max_bytes": int("op=clip: of a movie, or of a strip with its sound (default 2000000)."), "fps": num("op=clip: frames per second of the strip."), "embed": boolean("op=clip: return the movie itself; of a strip also its sound."), "xy": json!({"type": "array", "items": {}, "description": "op=pixel: [x, y] in pixels of the frame, or a list of them."}), "radius": int("op=pixel: 0..64."), "timeline": tl_s()})), run: sheet::run }.into(),
        D { name: "frame_sheet", title: "Compare frames", zh: "对比画面", core: false, ro: true, destr: false, idem: true, ops: &["compare", "lightbox"],
            desc: "Sheets of pictures to grade by, as frame_get makes them: every tile is the single frame of what it stands for. op=compare(clip? default the one under the playhead, with=versions | stills (ids? still:3) | clips (clips) | neighbours | reference (reference? a still or a clip, without: itself without grades and effects), at?, layout=grid | split) the clip with each of its versions (those of its own, then those its source shares), beside stills, other clips, or the clips before and behind it; split is one picture whose parts are those of the pictures ; lightbox(filter=graded, frame=middle | first | last | 25% | 12f, order=record | source, offset?) one picture of every clip that the filter keeps: all, graded, ungraded, windows, flag, flag:<colour>, label:<colour>, camera:<model>, space:<id>; kept counts them. frame_save writes both to a picture or to PDF pages. width, cols, scopes, stats, key, raw and bypass_grades as in frame_get.",
            schema: || obj(json!({"with": en(&crate::tiles::With::NAMES, "compare: with what."), "reference": st("still:3 or clip:5."), "layout": en(&["grid", "split"], "compare: tiles, or one picture in parts."), "filter": st("lightbox: which clips."), "frame": st("lightbox: first, middle, last, 25%, 12f."), "order": en(&["record", "source"], "lightbox."), "offset": int("lightbox: clips to skip."), "at": strs("compare: one time."), "clip": st("Clip."), "clips": clips_s(), "ids": strs("Stills."), "cols": int("Columns."), "scopes": boolean("Scopes below tiles."), "width": int("Output width in px (grids: total)."), "format": en(&["jpeg", "png"], "Image format."), "bypass_grades": boolean("Without node grades."), "raw": boolean("Camera code values."), "key": st("node:<clip>/<node> whose key is shown."), "stats": boolean("Add the numbers of scope_read."), "timeline": tl_s()})), run: sheet::compare }.into(),
        D { name: "frame_save", title: "Save frames", zh: "存储画面", core: false, ro: false, destr: true, idem: true, ops: &["frame", "grid", "before_after", "compare", "lightbox", "contact_sheet", "media"],
            desc: "Writes what frame_get shows to a picture file or PDF. op=frame(at | clip) one frame at the full size of the timeline ; grid(at | clips), before_after(at | clips), compare and lightbox as frame_sheet, contact_sheet(count? | every?, from?, to?; of a clip or of ids:[one media]), media(ids, at?) a sheet as it is shown, with labels and (scopes=true) scopes below the tiles. Extension: png (16 bit), jpg, tif, exr, dpx, heic (heic goes through the hardware encoder), up to 24 tiles; pdf: pages of up to 240 tiles, lossless 8 bit in the colour space of the output (HDR becomes sRGB). A frame whose media are missing is refused; on a sheet its tile says no picture. An existing file is replaced only with overwrite=true; recordings and other sources of the project never.",
            schema: || req(obj(json!({"path": st("Picture file to write."), "overwrite": boolean("Replace an existing file."), "at": strs("One or more times."), "clip": st("Clip (middle frame)."), "clips": clips_s(), "ids": strs("Media ids."), "with": en(&crate::tiles::With::NAMES, "compare: with what."), "reference": st("still:3 or clip:5."), "layout": en(&["grid", "split"], "compare: tiles, or one picture in parts."), "filter": st("lightbox: which clips."), "frame": st("lightbox: first, middle, last, 25%, 12f."), "order": en(&["record", "source"], "lightbox."), "offset": int("lightbox: clips to skip."), "count": int("Tiles for contact_sheet."), "every": dur_s("Between tiles."), "cols": int("Columns."), "scopes": boolean("Scopes below tiles."), "from": time_s(), "to": time_s(), "width": int("Sheets: total width in px, default 1280."), "bypass_grades": boolean("Without node grades."), "raw": boolean("Camera code values."), "key": st("node:<clip>/<node> whose key is shown."), "crop": json!({"type": "array", "items": {"type": "number", "minimum": 0, "maximum": 1}, "minItems": 4, "maxItems": 4, "description": "op=frame: [x, y, width, height], 0..1 of the frame from its top left: only that part, as wide as width says and never with more points than the timeline has."}), "space": st("op=frame: the space of a display that the picture is in (schema_get kind=spaces; default: the output of the timeline)."), "overlays": json!({"type": "array", "items": {"type": "string", "enum": ["safe", "thirds", "center", "timecode", "gamut_rec709", "gamut_p3", "illegal", "crushed", "clipped"]}, "description": "op=frame: drawn over it; the last five flag pixels and tell how many (flagged_px)."}), "node": st("before_after: node:<clip>/<node> that is left out on the left; frame: the picture as it comes out of it."), "channel": en(frame_own::CHANNELS, "op=frame, also with node=comp:<comp>/<node> of a composition: one channel as grey."), "timeline": tl_s()})), &["path"]), run: sheet::save }.into(),
        D { name: "scope_read", title: "Scopes as numbers", zh: "读取示波", core: true, ro: true, destr: false, idem: true, ops: &[],
            desc: "Numeric scopes of rendered frames, the same counters the scopes on screen draw: luma/RGB percentiles (0..1 of display code), clipping %, illegal and out-of-gamut %, crushed_pct (pixels with no channel above 0.15 %) and clipped_pct (with a channel at the top, in HDR the peak of the display), light levels in nits (HDR; above_white_pct: over the reference white of the project, which is white, by more than half a per cent, which is the next code of 10 bits), saturation, colour cast (Cb/Cr mean, and as hue in degrees of the vectorscope and saturation in per cent of its circle), mean in Lab (D65), skin-tone hue error, noise (deviation of luma, R, G and B, of the picture as it is measured: at most 960 px wide), 64-bin histogram (histogram=true). region: [x, y, w, h] of the frame: everything of that part alone. zones=true: shadows, midtones and highlights (thirds of the luma signal) with their share and their channels. at: times; clips: the middle frame of each, named in the result. format=compact gives one line per frame. Use to judge exposure, balance, matching and legality without looking. Where media are missing there are no numbers: one frame is refused, of several it says no_picture (clip, media, fault); damage: another picture stands in.",
            schema: || obj(json!({"at": strs("Times."), "clips": clips_s(), "histogram": boolean("Include histogram."), "region": nums("Part of the frame: x, y, w, h, 0..1 from the top left."), "zones": boolean("Shadows, midtones and highlights apart."), "format": en(&["full", "compact"], "Detail (default full)."), "bypass_grades": boolean("Before grading."), "timeline": tl_s()})), run: scopes }.into(),
        compare::tool().into(),
    ]
}
pub(super) fn opts(a: &Args, w: u32, h: u32) -> RenderOpts {
    RenderOpts { key: KEY.get(), bypass_grades: a.bool("bypass_grades").unwrap_or(false), raw: a.bool("raw").unwrap_or(false), ..RenderOpts::new(w, h) }
}
thread_local! {
    /// The node whose key the running command shows.
    static KEY: std::cell::Cell<Option<(Id, Id)>> = const { std::cell::Cell::new(None) };
}
pub(super) fn set_key(k: Option<(Id, Id)>) {
    KEY.set(k)
}
/// `key` of frame_get: the matte of a node (qualifier and windows) as grey.
pub(super) fn key_of(app: &App, a: &Args, seq: &Sequence) -> Result<Option<(Id, Id)>> {
    let Some(k) = a.str("key") else { return Ok(None) };
    match params::resolve(app, seq, k)? {
        // the nodes of the timeline's own grade belong to clip 0
        params::Target::Node(owner, n) if n != 0 => Ok(Some((if owner == seq.id { 0 } else { owner }, n))),
        params::Target::Node(..) => bail!("'{k}' has no grade yet: there is no key to show"),
        _ => bail!("key is the address of a node: node:<clip>/<node>"),
    }
}
pub(super) fn pack(img: &Img, a: &Args, label: String) -> Result<Image> {
    let png = a.str("format") == Some("png");
    Ok(Image {
        bytes: pn_media::encode_image(img, if png { ImageFormat::Png8 } else { ImageFormat::Jpeg }, 0.86)?,
        mime: if png { "image/png" } else { "image/jpeg" },
        label,
    })
}
pub(super) fn tile(imgs: &[Img], cols: usize, gap: u32) -> Img {
    let (w, h) = (imgs[0].w, imgs[0].h);
    let cols = cols.min(imgs.len()).max(1);
    let rows = imgs.len().div_ceil(cols);
    let (tw, th) = (w * cols as u32 + gap * (cols as u32 - 1), h * rows as u32 + gap * (rows as u32 - 1));
    let mut px = vec![[0.1, 0.1, 0.1, 1.0]; (tw * th) as usize];
    for (i, m) in imgs.iter().enumerate() {
        let (x0, y0) = ((i % cols) as u32 * (w + gap), (i / cols) as u32 * (h + gap));
        for y in 0..m.h.min(h) {
            let s = (y * m.w) as usize;
            let d = ((y0 + y) * tw + x0) as usize;
            let n = m.w.min(w) as usize;
            px[d..d + n].copy_from_slice(&m.px[s..s + n])
        }
    }
    Img { w: tw, h: th, px, color_space: imgs[0].color_space.clone() }
}
/// A frame of the state the command sees: inside a batch or a preview that is the draft, with its group grades and colour settings.
pub(super) fn shot(app: &App, seq: &SequenceRef, t: Time, o: &RenderOpts) -> Result<Picture> {
    app.engine.picture(&pn_render::Plan::build(&app.project(), seq, seq.rate.snap_down(t), o))
}
/// The same for a file: files of 16 bits hold more than half floats do.
pub(super) fn shot_for_file(app: &App, seq: &SequenceRef, t: Time, o: &RenderOpts) -> Result<Picture> {
    app.engine.picture_in(&pn_render::Plan::build(&app.project(), seq, seq.rate.snap_down(t), o), pn_gpu::fmt::RGBA32F)
}
fn fault(f: &pn_engine::frames::FrameFault) -> Value {
    json!({"clip": cid(f.clip), "media": mid(f.media), "source_frame": f.frame, "fault": f.fault, "another_picture_shown": f.shown, "why": f.text})
}
/// Says with a picture what is wrong with it: `damage` (another picture stands in), `no_picture` (there is none at all: a field stands for it).
pub(crate) fn told(o: &mut Value, p: &Picture) {
    for (key, shown) in [("damage", true), ("no_picture", false)] {
        let v: Vec<Value> = p.lacks.iter().filter(|f| f.shown == shown).map(fault).collect();
        if !v.is_empty() {
            o[key] = json!(v)
        }
    }
    if !p.behind.is_empty() {
        let one = |(b, inside): &(pn_engine::reached::Behind, Option<(Id, String)>)| {
            let mut v = super::media::behind_one(b, None);
            if let Some((id, name)) = inside {
                v["inside"] = json!(format!("{} {name}", cid(*id)))
            }
            v
        };
        o["behind_end"] = json!(p.behind.iter().map(one).collect::<Vec<_>>())
    }
}
/// Of pictures that stand for others, in words.
pub(crate) fn standing(p: &Picture) -> Vec<String> {
    let hurt = p.lacks.iter().filter(|f| f.shown).map(|f| format!("another picture: clip:{}: {}", f.clip, f.text));
    let behind = p.behind.iter().map(|(b, inside)| {
        let inside = inside.as_ref().map_or(String::new(), |(id, n)| format!(" (inside clip:{id} {n})"));
        format!("behind the end: {}{inside} is {:.2} s behind the end of its media at {}; its last picture stands there", b.shown(), b.by().secs(), b.end.unwrap_or_default().clock())
    });
    hurt.chain(behind).chain(p.shapes.iter().cloned()).collect()
}
/// A frame of a media item at a time of its own, through its default transform.
pub(super) fn media_frame(app: &App, p: &ProjectRef, m: &MediaItem, t: Time, o: &RenderOpts) -> Result<Picture> {
    let v = m.info.video.first().with_context(|| format!("'{}' has no video", m.name))?;
    let mut q = (**p).clone();
    let id = if p.media.contains_key(&m.id) { m.id } else { q.add_media(MediaItem { id: 0, ..m.clone() }) };
    // whether it is there is found out now
    q.media_mut(id)?.offline = false;
    let c = Clip { id: q.new_id(), media: id, name: m.name.clone(), src_in: t, dur: Time::SECOND, ..Default::default() };
    let track = Track { id: q.new_id(), clips: vec![std::sync::Arc::new(c)], ..Default::default() };
    let sid = q.add_sequence(Sequence { rate: v.rate, width: v.width, height: v.height, video: vec![std::sync::Arc::new(track)], ..Default::default() });
    let q = std::sync::Arc::new(q);
    let s = q.seq(sid).cloned().context("timeline")?;
    app.engine.picture(&pn_render::Plan::build(&q, &s, Time::ZERO, o))
}
/// The times that are asked for, then the middle of each clip that is (with the clip). What is asked for and shows nothing is refused.
pub(super) fn times(app: &App, a: &Args, seq: &Sequence) -> Result<Vec<(Time, Option<Id>)>> {
    let read = |x: &Value| parse_time(x, app, seq).with_context(|| crate::reasons::time("at", x, seq.rate, "a time"));
    let mut v = a.list("at").iter().map(|x| Ok((inside(seq, read(x)?)?, None))).collect::<Result<Vec<_>>>()?;
    let mut clips = a.clips("clips", app, seq)?;
    if a.get("clip").is_some() {
        clips.push(a.clip("clip", app, seq)?)
    }
    // the picture that is shown while a sound is heard is not its picture
    let heard = |c: &Id| seq.audio.iter().any(|t| t.index_of(*c).is_some());
    let (sound, seen): (Vec<Id>, Vec<Id>) = clips.into_iter().partition(heard);
    if !sound.is_empty() {
        let names = sound.iter().take(6).filter_map(|i| seq.clip(*i)).map(|c| format!("clip:{} {}", c.id, c.name)).collect::<Vec<_>>().join(", ");
        ensure!(!seen.is_empty(), "there is no picture of a clip of sound: {names}; name clips of video tracks, or times");
        value::warn(format!("clips of sound have no picture and are left out: {names}"));
    }
    for c in seen.iter().filter_map(|c| seq.clip(*c)) {
        v.push((inside(seq, c.start + c.dur / 2)?, Some(c.id)))
    }
    Ok(v)
}
pub(super) struct Unset;
impl Drop for Unset {
    fn drop(&mut self) {
        KEY.set(None)
    }
}
/// A cell for pictures of several shapes: none of them decides alone, every one fits inside.
pub(super) fn cell(width: u32, shapes: &[f64]) -> (u32, u32) {
    let mean = (shapes.iter().map(|s| s.ln()).sum::<f64>() / shapes.len().max(1) as f64).exp();
    (width & !1, ((width as f64 / mean).round() as u32 & !1).max(2))
}
/// The largest even size of a shape inside a cell.
pub(super) fn within(cell: (u32, u32), shape: f64) -> (u32, u32) {
    let w = (cell.0 as f64).min(cell.1 as f64 * shape);
    ((w as u32 & !1).max(2), ((w / shape) as u32 & !1).max(2))
}
/// A picture in the middle of a cell.
pub(super) fn centred(i: Img, cell: (u32, u32)) -> Img {
    if (i.w, i.h) == cell {
        return i;
    }
    let mut px = vec![[0.1, 0.1, 0.1, 1.0]; (cell.0 * cell.1) as usize];
    let (x, y) = ((cell.0 - i.w.min(cell.0)) / 2, (cell.1 - i.h.min(cell.1)) / 2);
    let n = i.w.min(cell.0) as usize;
    for k in 0..i.h.min(cell.1) {
        let (d, s) = (((y + k) * cell.0 + x) as usize, (k * i.w) as usize);
        px[d..d + n].copy_from_slice(&i.px[s..s + n])
    }
    Img { w: cell.0, h: cell.1, px, color_space: i.color_space }
}
/// What the renderer could not do as asked, once.
pub(super) fn warned(mut o: Value, mut w: Vec<String>) -> Value {
    w.sort();
    w.dedup();
    if !w.is_empty() {
        o["warnings"] = json!(w)
    }
    o
}
/// A value of a node as it is spoken (G-52a), to a tenth.
fn said(id: &str, v: f32) -> Value {
    json!((pn_model::spoken::of("node", id).show(v as f64) * 10.0).round() / 10.0 + 0.0)
}
fn r3(v: f32) -> Value {
    json!(((v as f64) * 1e4).round() / 1e4)
}
/// The numbers of the scopes, for a picture rendered in the project's output space.
pub(super) fn stats_of(app: &App, img: &Img) -> Result<ScopeStats> {
    let p = app.project();
    let c = p.color_shown();
    pn_render::scopes::measure_image_of(&pn_gpu::gpu().background, img, pn_render::Rendering { drt: pc::Drt::None, peak: c.peak_nits, white: c.paper_white, ..Default::default() })
}
fn color_of(s: &ScopeStats) -> ColorStats {
    s.color.unwrap_or_default()
}
pub(super) fn stats_json(s: &ScopeStats, hist: bool) -> Value {
    let c = |c: &ChannelStats| json!({"min": r3(c.min), "p05": r3(c.p05), "median": r3(c.median), "mean": r3(c.mean), "p95": r3(c.p95), "max": r3(c.max), "clip_low_pct": r3(c.clipped_low_pct), "clip_high_pct": r3(c.clipped_high_pct)});
    let (k, g) = (color_of(s), &s.gamut);
    let hue = pn_render::scopes::vector_hue([k.cast_cb, k.cast_cr]).map(|h| json!({"deg": r3(h[0]), "saturation_pct": r3(h[1])}));
    let mut o = json!({"luma": c(&s.luma), "r": c(&s.r), "g": c(&s.g), "b": c(&s.b), "saturation_mean": r3(k.saturation_mean), "saturation_p95": r3(k.saturation_p95), "cast_cb": r3(k.cast_cb), "cast_cr": r3(k.cast_cr), "cast_hue": hue, "illegal_pct": {"below": r3(g.below_pct), "above": r3(g.above_pct)}, "crushed_pct": r3(g.crushed_pct), "clipped_pct": r3(g.clipped_pct), "outside_gamut_pct": {"rec709": r3(g.outside_709_pct), "p3": r3(g.outside_p3_pct)}});
    if let Some(l) = &s.light {
        o["nits"] = json!({"max": r3(l.max_nits), "average": r3(l.average_nits), "p99": r3(l.p99_nits), "white": r3(l.white_nits), "above_white_pct": r3(l.above_reference_pct)})
    }
    if let (true, Some(e)) = (k.skin_pct > 0.5, k.skin_hue_error) {
        o["skin"] = json!({"pct": r3(k.skin_pct), "hue_error_deg": r3(e)})
    }
    if hist {
        // 16 of the 1024 codes each
        let bins: Vec<[u32; 4]> = s.histogram.chunks(16).map(|c| std::array::from_fn(|k| c.iter().map(|v| v[k]).sum())).collect();
        o["histogram_luma_r_g_b"] = json!(bins)
    }
    o
}
fn scopes(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let mut ts = times(app, a, &seq)?;
    if ts.is_empty() {
        ts.push((app.playhead(&seq), None))
    }
    ensure!(ts.len() <= 60, "at most 60 frames per call");
    let compact = a.str("format") == Some("compact");
    let (w, h) = Engine::fit_size(&seq, 960, 960);
    let region = scope_more::region(a)?;
    let (mut out, mut seen, mut refused) = (vec![], 0, None);
    for (t, clip) in ts {
        let mut pic = shot(app, &seq, t, &opts(a, w, h))?;
        if let Err(e) = pic.whole() {
            let mut o = json!({"at": time_json(&seq, t)});
            told(&mut o, &pic);
            if let Some(c) = clip {
                o["clip"] = json!(cid(c))
            }
            out.push(if compact { json!(format!("{} | {e}", tc(&seq, t))) } else { o });
            refused.get_or_insert(e);
            continue;
        }
        seen += 1;
        pic.image = scope_more::part(std::mem::take(&mut pic.image), region);
        let s = stats_of(app, &pic.image)?;
        let o = opts(a, w, h);
        if !o.raw && !o.bypass_grades {
            super::leaves::without_luts_at(&app.project(), &seq, t, "was measured")
        }
        if compact {
            out.push(json!(stats_line(&seq, t, clip, &s)));
            continue;
        }
        let mut o = json!({"at": time_json(&seq, t), "stats": stats_json(&s, a.bool("histogram").unwrap_or(false))});
        o["stats"]["lab_mean"] = scope_more::lab(&pic.image);
        if let Some(n) = scope_more::noise(&pic.image) {
            o["stats"]["noise"] = n
        }
        if a.bool("zones") == Some(true) {
            o["stats"]["zones"] = scope_more::zones(&pic.image)
        }
        if let Some(r) = region {
            o["region"] = json!(r)
        }
        told(&mut o, &pic);
        if let Some(c) = clip {
            o["clip"] = json!(cid(c))
        }
        out.push(o)
    }
    if let (0, Some(e)) = (seen, refused) {
        return Err(e);
    }
    Ok(json!({"timeline": format!("timeline:{}", seq.id), "frames": out, "scale": "0..1 display code values (0 = black, 1 = peak white)"}).into())
}
/// What a colourist reads first, in one line.
fn stats_line(seq: &Sequence, t: Time, clip: Option<Id>, s: &ScopeStats) -> String {
    let (k, l) = (color_of(s), &s.luma);
    let n = |v: f32| format!("{:.3}", v).trim_end_matches('0').trim_end_matches('.').to_string();
    let name = clip.and_then(|c| seq.clip(c)).map(|c| format!("clip:{} {} ", c.id, c.name)).unwrap_or_default();
    let skin = k.skin_hue_error.filter(|_| k.skin_pct > 0.5).map(|e| format!(" | skin {e:+.1} deg of {:.0} %", k.skin_pct)).unwrap_or_default();
    format!(
        "{name}{} | luma p5 {} median {} p95 {} | clipped {}/{} % | cast cb {:+.3} cr {:+.3} | saturation {}{skin}",
        tc(seq, t),
        n(l.p05),
        n(l.median),
        n(l.p95),
        n(l.clipped_low_pct),
        n(l.clipped_high_pct),
        k.cast_cb,
        k.cast_cr,
        n(k.saturation_mean)
    )
}
/// A picture to grade by: refused where another one stands in for it as well.
pub(super) fn exact(p: Picture) -> Result<Img> {
    if let Some(f) = p.lacks.iter().find(|f| f.shown) {
        bail!("no picture to go by: clip:{} is damaged there ({}); choose another place", f.clip, f.text)
    }
    real(p)
}
/// A picture for its numbers: refused where media are missing from it.
pub(super) fn real(p: Picture) -> Result<Img> {
    p.whole()?;
    Ok(p.image)
}
/// The table of a clip's transform and grade for an identity lattice of camera codes.
pub(crate) fn bake_clip_lut(app: &App, seq: &SequenceRef, c: &Clip, n: usize, output: Option<&str>) -> Result<pc::Lut> {
    let table = render_codes(app, seq, c, &pc::Lut::identity(n).table, output)?;
    Ok(pc::Lut { title: c.name.clone(), n, table, ..Default::default() })
}
/// The same for a file, nearest to the grade everywhere and not at its points alone (`lut_fit`); `shaper`: behind curves that put the points of the table where
/// the grade bends. `display`: what comes out is made for a display.
pub(crate) fn fit_clip_lut(app: &App, seq: &SequenceRef, c: &Clip, n: usize, output: Option<&str>, display: bool, shaper: bool) -> Result<pc::Lut> {
    use pc::lut_fit as fit;
    const FINE: usize = 65;
    // the points of a fine lattice, and the middles of its cells
    let lattice = pc::Lut::identity(FINE).table;
    let half = 0.5 / (FINE - 1) as f32;
    let middles = lattice.iter().filter(|p| p.iter().all(|v| *v < 1.0)).map(|p| p.map(|v| v + half));
    let codes: Vec<[f32; 3]> = lattice.iter().copied().chain(middles).collect();
    let want = render_codes(app, seq, c, &codes, output)?;
    let curve = if shaper { fit::curves(FINE, &want[..lattice.len()]) } else { vec![[0.0; 3], [1.0; 3]] };
    // (the first guess is what lies at its points)
    let points: Vec<[f32; 3]> = pc::Lut::identity(n).table.iter().map(|p| std::array::from_fn(|k| fit::straight(&curve, k, p[k]))).collect();
    let start = render_codes(app, seq, c, &points, output)?;
    let at: Vec<[f32; 3]> = codes.iter().map(|p| std::array::from_fn(|k| fit::bent(&curve, k, p[k]))).collect();
    let table = fit::fit(n, &start, &at, &want, display);
    Ok(pc::Lut { title: c.name.clone(), n, table, shaper: if shaper { curve } else { vec![] }, ..Default::default() })
}
/// What a clip's transform and grade make of camera codes.
fn render_codes(app: &App, seq: &SequenceRef, c: &Clip, codes: &[[f32; 3]], output: Option<&str>) -> Result<Vec<[f32; 3]>> {
    let p = app.project();
    let m = p.media.get(&c.media).context("the clip has no media")?.clone();
    let (w, h) = (2048u32, codes.len().div_ceil(2048).max(2) as u32);
    let pb = {
        let mut pb = pn_media::PixelBuffer::new(w, h, pn_gpu::fourcc(b"RGfA"))?;
        pb.map_write(0, |d, bpr| {
            for (i, v) in codes.iter().enumerate() {
                let o = i / w as usize * bpr + i % w as usize * 16;
                for (k, f) in [v[0], v[1], v[2], 1.0].iter().enumerate() {
                    d[o + k * 4..o + k * 4 + 4].copy_from_slice(&f.to_le_bytes())
                }
            }
        })?;
        pb.freeze()
    };
    let tex = pb.texture(0, pn_gpu::fmt::RGBA32F)?;
    let f = std::sync::Arc::new(pn_media::VideoFrame {
        pb,
        index: 0,
        pts: Time::ZERO,
        dur: Time::SECOND,
        crop: [0.0, 0.0, w as f32, h as f32],
        layout: pn_media::Layout::Rgba,
        color: Default::default(),
        planes: vec![tex],
        concealed: false,
    });
    let mut proj = (*p).clone();
    let mut m2 = (*m).clone();
    m2.info.video = vec![VideoStream { width: w, height: h, rate: seq.rate, ..Default::default() }];
    m2.offline = false;
    proj.media.insert(m.id, std::sync::Arc::new(m2));
    // (light of a space of work is in it already, and is no camera's)
    if pc::find_space(&c.input.space).is_some_and(|s| s.cat == pc::Category::Working) {
        proj.color.gamut_compress = false
    }
    let mut c2 = c.clone();
    c2.start = Time::ZERO;
    c2.video = ParamSet::default();
    c2.fx.clear();
    c2.set_fade_in(Time::ZERO);
    c2.set_fade_out(Time::ZERO);
    (c2.head, c2.tail) = (None, None);
    if let Some(g) = c2.grade.as_mut() {
        for nd in &mut std::sync::Arc::make_mut(g).nodes {
            nd.windows.clear()
        }
    }
    let tid = proj.new_id();
    let s = Sequence {
        rate: seq.rate,
        width: w,
        height: h,
        video: vec![std::sync::Arc::new(Track { id: tid, clips: vec![std::sync::Arc::new(c2)], ..Default::default() })],
        // (the timeline may have an output of its own)
        output: seq.output.clone(),
        peak_nits: seq.peak_nits,
        ..Default::default()
    };
    let sid = proj.add_sequence(s);
    let proj = std::sync::Arc::new(proj);
    let s = proj.seq(sid).unwrap().clone();
    let plan = pn_render::Plan::build(&proj, &s, Time::ZERO, &RenderOpts { quality: pn_render::Quality::High, output: output.map(str::to_string), ..RenderOpts::new(w, h) });
    let (img, _) = pn_render::render_image(&pn_gpu::gpu().background, &plan, &move |_: &pn_render::Need| Some(f.clone()))?;
    Ok(img.px[..codes.len()].iter().map(|q| [q[0], q[1], q[2]]).collect())
}
/// What the key of a picture asks for and nothing in it proves (`Balance::unsure`), in tenths of a stop as a person would say it; None when it is
/// as good as what was set.
fn unproven(b: &crate::balance::Balance, strength: f32, set: f32) -> Option<f32> {
    let x = (b.wanted * strength * 10.0).round() / 10.0;
    (b.unsure && x.abs() > 0.14 && (x - set).abs() > 0.095).then_some(x)
}
/// Set node-1 exposure/temp/tint/contrast/saturation so that the rendered frame lands on neutral, well-placed levels. An exposure that nothing proves
/// is left to the caller: `suggestion` is the call that sets it.
/// The clips of a call, by the name under which it gives them.
pub(crate) fn clips_or_clip(a: &Args) -> &'static str {
    if a.get("clips").is_none() && a.get("clip").is_some() { "clip" } else { "clips" }
}
pub(crate) fn auto_grade(app: &App, ctx: &Ctx, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let clips = crate::applies::pictures(seq, a.need_clips(clips_or_clip(a), app, seq)?)?;
    let k = a.f64("strength").unwrap_or(1.0) as f32;
    let mut report = vec![];
    let mut sets: Vec<(Id, [f32; 4], Option<f32>)> = vec![];
    for (i, id) in clips.iter().enumerate() {
        (ctx.progress)(i as f64 / clips.len() as f64, "analysing");
        ensure!(!(ctx.cancelled)(), "cancelled; nothing was changed");
        if !seq.find(*id).is_some_and(|f| f.0.kind == TrackKind::Video) {
            continue;
        }
        let b = balance_of(app, seq, *id)?;
        let v = [b.exposure, b.temp, b.tint].map(|x| x * k);
        // whole steps that a person would choose: a hundredth of a stop, half a unit
        let ct = if b.contrast > 0.0 { ((1.0 + (b.contrast - 1.0) * k) * 100.0).round() / 100.0 } else { 1.0 };
        let v = [(v[0] * 100.0).round() / 100.0, (v[1] * 2.0).round() / 2.0, (v[2] * 2.0).round() / 2.0, ct];
        let more = unproven(&b, k, v[0]);
        sets.push((*id, v, more));
        let mut r = json!({"clip": cid(*id), "exposure": r3(v[0]), "temp": r3(v[1]), "tint": r3(v[2]), "contrast": said("contrast", v[3]), "evidence": {"range_stops": r3(b.high - b.low), "key_stops": r3(b.key), "low_stops": r3(b.low), "high_stops": r3(b.high), "upper_stops": r3(b.upper), "tones": r3(b.tones), "weight": r3(b.weight), "chart": r3(b.chart), "burnt": r3(b.burnt), "hues": r3(b.hues), "low_key": b.low_key, "unsure": b.unsure, "neutral_share": r3(b.neutral_share), "confidence": r3(b.confidence), "tone_span_stops": r3(b.span), "rival": r3(b.rival), "grain_percent": r3(b.grain), "cast_mired": r3(b.cast[0]), "cast_tint": r3(b.cast[1])}});
        // why it is left as it is; what would look usual, where that is suggested
        if more.is_some() {
            r["evidence"]["wanted_stops"] = json!(r3(b.wanted));
        }
        if !b.reason().is_empty() {
            r["evidence"]["reason"] = json!(b.reason());
        }
        report.push(r);
    }
    ensure!(!sets.is_empty(), "no video clip given");
    super::leaves::without_luts(&app.begun(), sets.iter().filter_map(|s| seq.clip(s.0)), "was judged");
    let mut left = bound::Left::default();
    let r = app.mutate(a, "Auto grade", |p| {
        let mut nodes = vec![];
        for (id, v, _) in &sets {
            nodes.push(match left.clip(p, seq, *id, bound::Same::Media) {
                Some(_) => Some(apply_balance(p, seq.id, *id, v)?),
                None => None,
            })
        }
        left.some(nodes.iter().flatten().count())?;
        Ok(nodes)
    });
    let (nodes, info) = bound::kept(r, || format!("What was found: {}", json!(report)))?;
    let mut ops = vec![];
    for ((r, (id, _, more)), node) in report.iter_mut().zip(&sets).zip(&nodes) {
        if let (Some(x), Some(node)) = (more, node) {
            r["suggested_exposure"] = json!(r3(*x));
            ops.push(json!({"tool": "param_set", "args": {"target": format!("node:{id}/{node}"), "values": {"exposure": r3(*x)}}}));
        }
    }
    let report: Vec<Value> = report.into_iter().zip(&nodes).filter(|x| x.1.is_some()).map(|x| x.0).collect();
    let mut out = with(info, json!({"clips": report}));
    if !ops.is_empty() {
        out["suggestion"] = json!({"tool": "batch", "args": {"ops": ops, "label": "Suggested exposure"}});
    }
    left.say(&mut out);
    Ok(out.into())
}
/// Judges what reaches the first corrector of a clip, at three places of it; the middle one decides when they agree.
fn balance_of(app: &App, seq: &SequenceRef, clip: Id) -> Result<crate::balance::Balance> {
    use crate::part::{fit, graph_input, part};
    let p = app.begun();
    let c = seq.clip(clip).context("no such clip")?;
    let node = c.grade.as_ref().and_then(|g| g.nodes.iter().find(|n| n.kind == NodeType::Corrector)).map_or(0, |n| n.id);
    let (w, h) = fit(seq, 320, 320);
    let mut all = vec![];
    for k in [0.5, 0.2, 0.8] {
        let t = seq.rate.snap_down(c.start + c.dur.mul_f64(k));
        let Some(q) = part(&p, seq, clip, t, node, true, |g| graph_input(g, node)) else { continue };
        let sp = q.space;
        let px: Vec<[f32; 3]> = q.pixels(&app.engine, w, h)?.iter().map(|c| c.map(|v| sp.tf.decode(v as f64) as f32)).collect();
        all.push(crate::balance::judge(&px, w as usize, sp.gamut));
    }
    ensure!(!all.is_empty(), "clip:{clip} has no picture to judge");
    let mut out = all[0];
    let med = |f: &dyn Fn(&crate::balance::Balance) -> f32| {
        let mut v: Vec<f32> = all.iter().map(f).collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    out.contrast = med(&|b| b.contrast);
    (out.exposure, out.temp, out.tint, out.key) = (med(&|b| b.exposure), med(&|b| b.temp), med(&|b| b.tint), med(&|b| b.key));
    (out.span, out.rival, out.grain) = (med(&|b| b.span), med(&|b| b.rival), med(&|b| b.grain));
    (out.tones, out.asked, out.weight, out.chart) = (med(&|b| b.tones), med(&|b| b.asked), med(&|b| b.weight), med(&|b| b.chart));
    (out.low_key, out.unsure) = (med(&|b| b.low_key as u8 as f32) > 0.5, med(&|b| b.unsure as u8 as f32) > 0.5);
    out.wanted = if out.low_key { 0.0 } else { med(&|b| b.wanted) };
    (out.cast, out.confidence) = ([med(&|b| b.cast[0]), med(&|b| b.cast[1])], med(&|b| b.confidence));
    Ok(out)
}
/// On the first corrector: its id.
fn apply_balance(p: &mut Project, sid: Id, id: Id, v: &[f32; 4]) -> Result<Id> {
    let s = schemas::node();
    let mut node = 0;
    ed::mutate_grade(p, sid, id, |g| {
        let n = g.nodes.iter_mut().find(|n| n.kind == NodeType::Corrector).context("no corrector node")?;
        node = n.id;
        for (k, x) in ["exposure", "temp", "tint"].iter().zip(v) {
            n.params.set_f(s, k, *x)?
        }
        // a contrast that has nothing to be corrected stays what it is
        if v[3] != 1.0 {
            n.params.set_f(s, "contrast", v[3])?
        }
        Ok(())
    })?;
    Ok(node)
}
pub(crate) fn match_grade(app: &App, ctx: &Ctx, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let clips = crate::applies::pictures(seq, a.need_clips(clips_or_clip(a), app, seq)?)?;
    let rid = a.clip("reference", app, seq)?;
    let rc = seq.clip(rid).unwrap().clone();
    let t = match a.time("at", app, seq)? {
        Some(t) => crate::there::within(seq, &rc, t)?,
        None => rc.start + rc.dur / 2,
    };
    let k = a.f64("strength").unwrap_or(1.0);
    let by_palette = a.str("method") == Some("palette");
    // by the numbers of the space that nodes work in, or of the picture as it is shown
    let working = a.str("space").unwrap_or("working") == "working";
    ensure!(working || !by_palette, "method=palette is of the working space: leave space out");
    let space = app.project().color.working.clone();
    let (w, h) = Engine::fit_size(seq, 640, 640);
    let shown = exact(shot(app, seq, t, &RenderOpts { only: Some(rid), ..RenderOpts::new(w, h) })?)?;
    let reference = if working { Some(exact(shot(app, seq, t, &match_look::opts(seq, &space, rid, 480))?)?) } else { None };
    let numbers = reference.as_ref().map(|r| match_look::Numbers::of(r, by_palette.then(|| pc::space(&space)))).transpose()?;
    let target = stats_of(app, &shown)?;
    let mut sets = vec![];
    let mut report = vec![];
    for (i, id) in clips.iter().enumerate() {
        if *id == rid || !seq.find(*id).is_some_and(|f| f.0.kind == TrackKind::Video) {
            continue;
        }
        (ctx.progress)(i as f64 / clips.len() as f64, "matching");
        ensure!(!(ctx.cancelled)(), "cancelled; nothing was changed");
        let c = seq.clip(*id).unwrap();
        if let (Some(want), Some(img)) = (&numbers, &reference) {
            let (v, before, after) = match_look::solve(app, seq, c, &space, want, k, by_palette)?;
            let mut o = json!({"clip": cid(*id), "distance_before": r3(before.apart(want) as f32), "distance_after": r3(after.apart(want) as f32), "exposure": r3(v[0]), "temp": r3(v[1]), "tint": r3(v[2]), "contrast": said("contrast", v[3]), "saturation": said("saturation", v[4])});
            let curves = if by_palette {
                let (q, bands, was, is) = match_look::palette(app, seq, c, &space, &v, img, k)?;
                o["palette"] = json!({"families": bands, "distance_before": r3(was as f32), "distance_after": r3(is as f32), "hue_hue": q.hue_hue, "hue_sat": q.hue_sat, "hue_lum": q.hue_lum});
                Some(q)
            } else {
                None
            };
            sets.push((*id, v, curves));
            report.push(o);
            continue;
        }
        let (v, before, after) = solve(app, seq, c, Some(&target), k)?;
        sets.push((*id, v, None));
        let d = |s: &ScopeStats| {
            let (a, b) = (color_of(s), color_of(&target));
            ((s.luma.median - target.luma.median).powi(2)
                + (a.cast_cb - b.cast_cb).powi(2) * 9.0
                + (a.cast_cr - b.cast_cr).powi(2) * 9.0
                + (a.saturation_mean - b.saturation_mean).powi(2) * 0.25)
                .sqrt()
        };
        report.push(json!({"clip": cid(*id), "distance_before": r3(d(&before)), "distance_after": r3(d(&after)), "exposure": r3(v[0]), "temp": r3(v[1]), "tint": r3(v[2]), "contrast": said("contrast", v[3]), "saturation": said("saturation", v[4])}));
    }
    super::leaves::without_luts(&app.begun(), seq.clip(rid).into_iter().chain(sets.iter().filter_map(|s| seq.clip(s.0))), "was matched");
    let mut left = bound::Left::default();
    let r = app.mutate(a, "Match grade", |p| {
        let mut n = 0;
        for (id, v, curves) in &sets {
            if left.clip(p, seq, *id, bound::Same::Media).is_some() {
                apply_basic(p, seq.id, *id, v)?;
                if let Some(c) = curves {
                    match_look::put_palette(p, seq.id, *id, c)?
                }
                n += 1;
            }
        }
        left.some(n)
    });
    let (_, info) = bound::kept(r, || format!("What was found: {}", json!(report)))?;
    let report: Vec<Value> = report.into_iter().zip(&sets).filter(|x| !left.has(x.1.0)).map(|x| x.0).collect();
    let mut o = with(info, json!({"reference": cid(rid), "at": time_json(seq, t), "matched": report, "method": if by_palette { "palette" } else { "basic" }, "taken": format!("{}; what is set is the first corrector of each clip's own nodes{}", if working { format!("the pictures in the working space ({space}), with the grades of groups") } else { "the pictures as they are shown, with the grades of groups".to_string() }, if by_palette { format!(", and the hue curves of a node '{}' behind the last one", match_look::PALETTE) } else { String::new() })}));
    left.say(&mut o);
    Ok(o.into())
}
pub(super) fn apply_basic(p: &mut Project, sid: Id, id: Id, v: &[f32; 5]) -> Result<()> {
    let s = schemas::node();
    ed::mutate_grade(p, sid, id, |g| {
        let n = g.nodes.iter_mut().find(|n| n.kind == NodeType::Corrector).context("no corrector node")?;
        for (k, x) in ["exposure", "temp", "tint", "contrast", "saturation"].iter().zip(v) {
            n.params.set_f(s, k, *x)?
        }
        Ok(())
    })
}
/// Damped coordinate iteration against rendered statistics.
fn solve(app: &App, seq: &SequenceRef, c: &ClipRef, target: Option<&ScopeStats>, k: f64) -> Result<([f32; 5], ScopeStats, ScopeStats)> {
    let (w, h) = Engine::fit_size(seq, 480, 480);
    let t = c.start + c.dur / 2;
    let base = app.begun();
    let render = |v: &[f32; 5]| -> Result<ScopeStats> {
        let mut p = (*base).clone();
        apply_basic(&mut p, seq.id, c.id, v)?;
        let p = std::sync::Arc::new(p);
        let s = p.seq(seq.id).unwrap().clone();
        let plan = pn_render::Plan::build(&p, &s, s.rate.snap_down(t), &RenderOpts { only: Some(c.id), ..RenderOpts::new(w, h) });
        stats_of(app, &exact(app.engine.picture(&plan)?)?)
    };
    let mut v = [0f32, 0.0, 0.0, 1.0, 1.0];
    let before = render(&v)?;
    let (med, spread, cb, cr, sat) = match target {
        Some(t) => (t.luma.median, t.luma.p95 - t.luma.p05, color_of(t).cast_cb, color_of(t).cast_cr, color_of(t).saturation_mean),
        None => {
            let c = color_of(&before);
            (
                0.42,
                (before.luma.p95 - before.luma.p05).clamp(0.55, 0.82),
                c.cast_cb * 0.25,
                c.cast_cr * 0.25,
                c.saturation_mean.clamp(0.22, 0.45),
            )
        }
    };
    let mut s = before.clone();
    for _ in 0..7 {
        v[0] = (v[0] + ((med.max(0.02) / s.luma.median.max(0.02)).log2() * 1.5).clamp(-1.0, 1.0)).clamp(-4.0, 4.0);
        v[3] = (v[3] * ((spread / (s.luma.p95 - s.luma.p05).max(0.05)).clamp(0.75, 1.3)).powf(0.6)).clamp(0.6, 1.8);
        // warm axis raises Cr and lowers Cb; tint axis (magenta) raises both
        let k = color_of(&s);
        let (ecb, ecr) = (cb - k.cast_cb, cr - k.cast_cr);
        v[1] = (v[1] + ((ecr - ecb) * 320.0).clamp(-25.0, 25.0)).clamp(-120.0, 120.0);
        v[2] = (v[2] + ((ecr + ecb) * 260.0).clamp(-20.0, 20.0)).clamp(-100.0, 100.0);
        v[4] = (v[4] * ((sat / k.saturation_mean.max(0.03)).clamp(0.8, 1.25)).powf(0.6)).clamp(0.4, 1.8);
        s = render(&v)?;
        let k = color_of(&s);
        if (s.luma.median - med).abs() < 0.008
            && (k.cast_cb - cb).abs() < 0.002
            && (k.cast_cr - cr).abs() < 0.002
            && (k.saturation_mean - sat).abs() < 0.015
        {
            break;
        }
    }
    if k < 1.0 {
        let k = k as f32;
        for (x, n) in v.iter_mut().zip([0.0, 0.0, 0.0, 1.0, 1.0]) {
            *x = n + (*x - n) * k
        }
        s = render(&v)?
    }
    Ok((v, before, s))
}
