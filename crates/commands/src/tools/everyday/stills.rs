use super::*;
use pn_engine::variables::{Scope, expand};
use pn_media::ImageFormat;
use pn_render::{Quality, RenderOpts};

pub(super) fn tool() -> D {
    D { name: "still_export", title: "Save stills", zh: "批量存储静帧", core: false, ro: false, destr: false, idem: false, ops: &["markers", "clips", "times", "plan"],
        desc: "Frames of the timeline as picture files in full size, one file each. op=markers(folder, color?, from?, to?) one per marker that is not disabled ; clips(folder, clips, which=first|middle|last) ; times(folder, at:[...]) ; plan(as: markers | clips | times, …) names and times without writing. format: png (16 bit, default), tif (16 bit), jpg, heic, exr (half float), dpx (10 bit); every file carries the colour space of the picture where the format can. name: a template, default \"{timeline}_{tc}\": words {timeline} {index:3} {tc} {marker} {note} {color} {clip} {media} {scene} and everything of variables(op=list). Names that would be the same get _2, _3. Files that exist are refused unless overwrite=true. size: [w,h] (default the timeline's). bypass_grades as in frame_get.",
        schema: || obj(json!({"folder": st("Folder the files go to (it is made when it is not there)."), "as": en(&["markers", "clips", "times"], "plan: of what."), "name": st("Template of the names, without extension."), "format": en(&["png", "tif", "jpg", "heic", "exr", "dpx"], "File format (default png)."), "color": st("Only markers of this colour."), "from": time_s(), "to": time_s(), "at": strs("Times."), "clips": clips_s(), "which": en(&["first", "middle", "last"], "Frame of each clip (default middle)."), "size": nums("[width,height]"), "quality": num("jpg, heic: 0..1 (default 0.95)."), "overwrite": boolean("Replace files that exist."), "bypass_grades": boolean("Without node grades."), "timeline": tl_s()})), run }
}
/// Words of the place of a still.
const PLACE: [&str; 5] = ["tc", "frame", "marker", "note", "color"];
struct Shot {
    t: Time,
    name: String,
    marker: Option<Marker>,
}
fn format(a: &Args) -> (&'static str, ImageFormat) {
    match a.str("format").unwrap_or("png") {
        "tif" => ("tif", ImageFormat::Tiff16),
        "jpg" => ("jpg", ImageFormat::Jpeg),
        "heic" => ("heic", ImageFormat::Heic),
        "exr" => ("exr", ImageFormat::Exr),
        "dpx" => ("dpx", ImageFormat::Dpx10),
        _ => ("png", ImageFormat::Png16),
    }
}
/// What a file name may not have becomes "_".
fn file_safe(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect();
    let t = t.trim().trim_start_matches('.').trim().to_string();
    if t.is_empty() { "still".into() } else { t.chars().take(180).collect() }
}
fn shots(app: &App, a: &Args, seq: &SequenceRef, what: &str) -> Result<Vec<Shot>> {
    let p = app.project();
    let end = seq.duration();
    let mut v: Vec<(Time, Option<Marker>)> = match what {
        "markers" => {
            let color = a.str("color").map(|c| serde_json::from_value::<LabelColor>(json!(c.to_ascii_lowercase())).map_err(|e| anyhow!("unknown colour '{c}': {e}"))).transpose()?;
            let (f, t) = crate::there::range(app, a, seq)?;
            let (f, t) = (f.unwrap_or(Time::ZERO), t.unwrap_or(Time::MAX));
            let m: Vec<_> = seq.markers.iter().filter(|m| !m.off && m.t >= f && m.t < t && color.is_none_or(|c| m.color == c)).cloned().collect();
            ensure!(!m.is_empty(), "'{}' has no such markers", seq.name);
            m.into_iter().map(|m| (m.t, Some(m))).collect()
        }
        "clips" => {
            let fd = seq.rate.frame_dur();
            let mut c: Vec<&ClipRef> = a.need_clips("clips", app, seq)?.iter().filter_map(|i| seq.clip(*i)).collect();
            c.sort_by_key(|c| c.start);
            c.iter().map(|c| (match a.str("which") { Some("first") => c.start, Some("last") => c.end() - fd, _ => c.start + c.dur / 2 }, None)).collect()
        }
        _ => {
            let v = a.list("at").iter().map(|x| parse_time(x, app, seq).with_context(|| format!("'at': {x} is no time of the timeline"))).collect::<Result<Vec<_>>>()?;
            ensure!(!v.is_empty(), "'at' is required: times");
            v.into_iter().map(|t| (t, None)).collect()
        }
    };
    for (t, m) in &mut v {
        *t = seq.rate.snap_down(*t);
        ensure!(*t < end, "{}{} lies behind the end of '{}' ({})", m.as_ref().map(|m| format!("marker '{}' at ", m.name)).unwrap_or_default(), tc(seq, *t), seq.name, tc(seq, end));
    }
    ensure!(v.len() <= 5000, "{} stills in one call; at most 5000", v.len());
    let n = v.len() as i64;
    // words of the place come before those of the clip that is there
    let mut template = a.str("name").unwrap_or("{timeline}_{tc}").to_string();
    for w in PLACE {
        for end in ["}", "|", ":"] {
            template = template.replace(&format!("{{{w}{end}"), &format!("{{place_{w}{end}"))
        }
    }
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    v.into_iter()
        .enumerate()
        .map(|(i, (t, m))| {
            let c = seq.video.iter().rev().filter(|k| !k.muted).find_map(|k| k.at(t).map(|x| x.1.clone()).filter(|c| c.enabled));
            let media = c.as_ref().and_then(|c| p.media.get(&c.media)).cloned();
            let color = m.as_ref().and_then(|m| serde_json::to_value(m.color).ok()).and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
            let says = [tc(seq, t), seq.rate.to_frame(t).to_string(), m.as_ref().map_or(String::new(), |m| m.name.clone()), m.as_ref().map_or(String::new(), |m| m.note.clone()), color];
            let mut q = (*p).clone();
            q.vars.extend(PLACE.iter().zip(says).map(|(w, x)| (format!("place_{w}"), x)));
            let s = Scope { project: Some(&q), timeline: Some(seq), clip: c.as_deref(), media: media.as_deref(), index: i as i64 + 1, count: n, now: crate::versions::unix_now() };
            let base = file_safe(&expand(&template, &s)?);
            let k = seen.entry(base.to_lowercase()).or_default();
            *k += 1;
            let name = if *k > 1 { format!("{base}_{k}") } else { base };
            Ok(Shot { t, name, marker: m })
        })
        .collect()
}
fn run(app: &App, ctx: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let plan = a.op() == "plan";
    let what = if plan { a.str("as").unwrap_or("markers") } else { a.op() };
    let v = shots(app, a, &seq, what)?;
    let (ext, fmt) = format(a);
    let folder = match a.str("folder") {
        Some(f) => Some(abs_path(f)),
        None if plan => None,
        None => bail!("'folder' is required"),
    };
    let path = |s: &Shot| folder.as_ref().map(|f| f.join(format!("{}.{ext}", s.name)));
    let row = |s: &Shot| {
        let mut o = json!({"at": time_json(&seq, s.t), "name": format!("{}.{ext}", s.name)});
        if let Some(m) = &s.marker {
            o["marker"] = json!({"id": m.id, "name": m.name})
        }
        if let Some(p) = path(s) {
            o["path"] = json!(p);
            o["exists"] = json!(p.exists())
        }
        o
    };
    if plan {
        return Ok(json!({"count": v.len(), "stills": v.iter().map(row).collect::<Vec<_>>()}).into());
    }
    let folder = folder.clone().context("folder")?;
    let overwrite = a.bool("overwrite") == Some(true);
    // nothing is written when one of the files is there already, or may not be written
    if !overwrite {
        let there: Vec<String> = v.iter().filter_map(path).filter(|p| p.exists()).map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
        ensure!(there.is_empty(), "{} of {} files exist in {}: {}{}; overwrite=true replaces them, or choose another name", there.len(), v.len(), folder.display(), there.iter().take(5).cloned().collect::<Vec<_>>().join(", "), if there.len() > 5 { " …" } else { "" });
    }
    for p in v.iter().filter_map(path) {
        crate::files::allowed(app, &p, overwrite)?;
    }
    let (w, h) = match a.get("size") {
        Some(v) => super::super::project::size_of(v)?,
        None => (seq.width, seq.height),
    };
    let q = a.f64("quality").unwrap_or(0.95);
    ensure!((0.05..=1.0).contains(&q), "'quality' is out of range: 0.05 to 1");
    let o = RenderOpts { quality: Quality::High, bypass_grades: a.bool("bypass_grades").unwrap_or(false), beyond: format(a).1 == ImageFormat::Exr, ..RenderOpts::new(w, h) };
    let (mut rows, mut warnings, mut left) = (vec![], vec![], vec![]);
    for (i, s) in v.iter().enumerate() {
        if (ctx.cancelled)() {
            bail!("cancelled after {} of {} stills, which are in {}", i, v.len(), folder.display())
        }
        (ctx.progress)(i as f64 / v.len() as f64, &s.name);
        let pic = super::super::view::shot_for_file(app, &seq, s.t, &o)?;
        let mut r = row(s);
        super::super::view::told(&mut r, &pic);
        if let Err(e) = pic.to_keep() {
            if let Err(e) = pn_engine::drawn(&pic.info) {
                r["why"] = json!(e.to_string())
            }
            left.push((r, e));
            continue;
        }
        let img = &pic.image;
        let p = path(s).context("path")?;
        // made for the first picture: a call that is refused leaves no folder behind
        pn_base::ground::folder(&folder)?;
        let b = pn_media::encode_image(img, fmt, q as f32)?;
        crate::makers::frames_of(app, &seq, &[s.t], || crate::files::put(app, a, &p, &b))?;
        r["size"] = json!([img.w, img.h]);
        rows.push(r);
        warnings.extend(pic.info.warnings);
    }
    if rows.is_empty() {
        if let Some((_, e)) = left.into_iter().next() {
            return Err(e);
        }
        bail!("no still to write")
    }
    warnings.sort();
    warnings.dedup();
    let mut out = json!({"count": rows.len(), "folder": folder, "stills": rows});
    if !left.is_empty() {
        out["not_written"] = json!(left.into_iter().map(|x| x.0).collect::<Vec<_>>())
    }
    if !warnings.is_empty() {
        out["warnings"] = json!(warnings)
    }
    Ok(out.into())
}
