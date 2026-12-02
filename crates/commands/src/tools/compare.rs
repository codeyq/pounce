//! `frame_compare`: two pictures, from wherever they come, in the same size, and how far they are apart (`crate::difference`).
use super::pictures::Pic;
use super::*;
use crate::difference;
use pn_media::Image as Img;
use pn_render::{Quality, RenderOpts};

pub(super) fn tool() -> D {
    D {
        name: "frame_compare",
        title: "Compare frames",
        zh: "比较画面",
        core: false,
        ro: true,
        destr: false,
        idem: true,
        ops: &[],
        desc: "How far two pictures are apart. a and b: times, \"clip:12\" (middle frame), \"still:4\" of the gallery, or paths of pictures or movies (\"/x/film.mov@12.5\" = at 12.5 s, \"@300f\" = frame 300). Frames are rendered at the size of the file or still they are compared with. Over every pixel, as displayed (what is beyond the code range counts as its end): delta_e2000_mean, _max and _zones (means of the ninths, top left first; HDR: white is 203 nits), psnr_db of the RGB code values (\"identical\" when they are), ssim_luma (11x11 Gaussian window), histogram_distance (luma, r, g, b: how far the tones would have to move on average, 0..1 of the code range). metrics: only these. image=true returns the difference b - a, four times, on grey. Where media are missing there are no numbers: it is refused and says which; damage: another picture stands in.",
        schema: || {
            req(
                obj(
                    json!({"a": st("Time, clip, still or path."), "b": st("Time, clip, still or path."), "metrics": strs("delta_e, psnr, ssim, histogram (default all)."), "image": boolean("Return difference image."), "format": en(&["jpeg", "png"], "Image format (default jpeg)."), "timeline": tl_s()}),
                ),
                &["a", "b"],
            )
        },
        run,
    }
}
const METRICS: [&str; 4] = ["delta_e", "psnr", "ssim", "histogram"];

enum Side {
    /// A finished picture, and how frames are rendered that are compared with it.
    Picture(Img, Quality),
    Frame(Time),
    Movie(Box<MediaItem>, Time),
}
fn side(app: &App, seq: &SequenceRef, s: &str) -> Result<Side> {
    if let Some(id) = s.strip_prefix("still:") {
        let id = parse_id(id).with_context(|| format!("'{s}' is not a still; use e.g. \"still:4\""))?;
        let p = app.project();
        let x = p.stills.iter().find(|x| x.id == id).with_context(|| format!("no still:{id}"))?;
        let f = std::path::Path::new(&x.image_path);
        ensure!(f.exists(), "no picture: the one of still:{id} '{}' is missing: there is no file {}", x.name, f.display());
        // as `still` renders them
        return Ok(Side::Picture(pn_render::sizing::reference_image(pn_media::load_image(f)?, &x.sizing, (seq.width, seq.height))?, Quality::Normal));
    }
    // a file; of a movie a time may follow: "/x/film.mov@12.5"
    let (path, at) = match s.rsplit_once('@') {
        Some((p, t)) if !abs_path(s).exists() && abs_path(p).is_file() => (p, Some(t)),
        _ => (s, None),
    };
    if s.contains('/') && abs_path(path).exists() {
        let file = abs_path(path);
        // (a file that belongs to no project is looked at by nobody else)
        app.engine.frames.look_again(&std::collections::HashSet::from([&*file.to_string_lossy()]));
        if let Some(v) = pn_media::probe(&file).ok().filter(|i| i.has_video() && !i.is_still()) {
            let m = MediaItem { name: file_name(path).into(), path: file.to_string_lossy().into_owned(), info: v, ..Default::default() };
            let rate = m.info.video.first().map(|v| v.rate).unwrap_or_default();
            let t = match at {
                Some(t) => parse_dur(&json!(t), rate).with_context(|| format!("'{t}' is not a time of the file"))?,
                None => Time::ZERO,
            };
            ensure!(t.0 >= 0 && t < m.info.duration, "{} s is outside of {} ({:.3} s)", t.secs(), file.display(), m.info.duration.secs());
            return Ok(Side::Movie(Box::new(m), t));
        }
        ensure!(at.is_none(), "{} is not a movie: a time makes no sense", file.display());
        // as `frame_save` renders them
        return Ok(Side::Picture(pn_media::load_image(&file)?, Quality::High));
    }
    ensure!(!s.contains('/'), "no picture: there is no file {} (missing)", abs_path(path).display());
    // one of another timeline is no time
    if let Some(id) = s.strip_prefix("clip:").and_then(parse_id).filter(|i| seq.clip(*i).is_none()) {
        return Err(crate::args::no_clip(&app.project(), seq, id));
    }
    let t = match s.strip_prefix("clip:").and_then(parse_id).and_then(|i| seq.clip(i)) {
        Some(c) => c.start + c.dur / 2,
        None => crate::there::inside(seq, parse_time(&json!(s), app, seq)?)?,
    };
    super::leaves::without_luts_at(&app.project(), seq, t, "was compared");
    Ok(Side::Frame(t))
}
/// The size both are compared in, and how frames are rendered for it.
fn size(seq: &Sequence, sides: [&Side; 2]) -> (u32, u32, Quality) {
    let movie = |m: &MediaItem| {
        let v = m.info.video.first()?;
        Some(pn_engine::Engine::fit_size(&Sequence { width: v.width, height: v.height, ..Default::default() }, 1280, 1280))
    };
    for s in sides {
        if let Side::Picture(i, q) = s {
            return (i.w, i.h, *q);
        }
    }
    let (w, h) = match sides {
        [Side::Movie(a, _), Side::Movie(..)] => movie(a),
        _ => None,
    }
    .unwrap_or_else(|| pn_engine::Engine::fit_size(seq, 1280, 1280));
    (w, h, Quality::Normal)
}
/// Frames are rendered in no size that has another shape than theirs, nor in one that no renderer makes.
fn fits(name: &str, own: (u32, u32), (w, h): (u32, u32)) -> Result<()> {
    let (a, b) = (own.0 as f64 / own.1.max(1) as f64, w as f64 / h.max(1) as f64);
    // a pixel more or less is rounding
    let round = 1.5 / w.min(h).max(1) as f64;
    ensure!((a / b - 1.0).abs() <= round.max(0.004), "the pictures differ in shape: {name} is {}x{}, the other one {w}x{h}", own.0, own.1);
    ensure!(w <= 8192 && h <= 8192, "{w}x{h} is too large a picture to render frames for; at most 8192 pixels on each side");
    Ok(())
}
fn picture(app: &App, seq: &SequenceRef, s: Side, (w, h, quality): (u32, u32, Quality)) -> Result<(Img, Value)> {
    // every time by the same code: what did not change has no difference
    let o = RenderOpts { quality, exact: true, ..RenderOpts::new(w, h) };
    let pic: Pic = match s {
        Side::Picture(i, _) => return Ok((i, Value::Null)),
        Side::Frame(t) => {
            fits("the timeline", (seq.width, seq.height), (w, h))?;
            // as files have it
            super::view::shot_for_file(app, seq, t, &o)?.into()
        }
        Side::Movie(m, t) => {
            let v = m.info.video.first().context("no picture")?;
            fits(&m.name, (v.width, v.height), (w, h))?;
            Pic::of_media(app, &m, t, &o)?
        }
    };
    pic.whole()?;
    let damage = pic.damage();
    Ok((pic.image, damage))
}
fn r4(v: f64) -> Value {
    json!((v * 1e4).round() / 1e4)
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let only: Vec<String> = a.list("metrics").iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
    if let Some(x) = only.iter().find(|m| !METRICS.contains(&m.as_str())) {
        bail!("metrics: there is no '{x}'. Use: {}", METRICS.join(", "))
    }
    let on = |m: &str| only.is_empty() || only.iter().any(|x| x == m);
    let (x, y) = (side(app, &seq, a.need("a")?)?, side(app, &seq, a.need("b")?)?);
    let size = size(&seq, [&x, &y]);
    let ((x, dx), (y, dy)) = (picture(app, &seq, x, size)?, picture(app, &seq, y, size)?);
    let (mut x, mut y) = (x, y);
    difference::shown(&mut x);
    difference::shown(&mut y);
    difference::comparable(&x, &y)?;
    let mut o = json!({"size": [x.w, x.h]});
    if on("delta_e") {
        let d = difference::delta_e(&x, &y);
        (o["delta_e2000_mean"], o["delta_e2000_max"]) = (r4(d.mean), r4(d.max));
        o["delta_e2000_zones"] = json!(d.zones.map(|r| r.map(|v| json!((v * 1e2).round() / 1e2))))
    }
    if on("psnr") {
        o["psnr_db"] = difference::psnr(&x, &y).map_or(json!("identical"), r4)
    }
    if on("ssim") {
        // none where the window does not fit
        o["ssim_luma"] = difference::ssim(&x, &y).map_or(Value::Null, r4)
    }
    if on("histogram") {
        let [l, r, g, b] = difference::histogram_distance(&x, &y).map(r4);
        o["histogram_distance"] = json!({"luma": l, "r": r, "g": g, "b": b})
    }
    if pn_color::space(&x.color_space) != pn_color::space(&y.color_space) {
        o["spaces"] = json!([x.color_space, y.color_space]);
        if on("psnr") || on("ssim") || on("histogram") {
            o["warnings"] = json!([format!(
                "a is {}, b is {}: PSNR, SSIM and the histograms compare code values as they are; delta_e2000 compares colours",
                x.color_space, y.color_space
            )])
        }
    }
    let hurt: serde_json::Map<String, Value> =
        [("a", dx), ("b", dy)].into_iter().filter(|x| !x.1.is_null()).map(|(k, v)| (k.to_string(), v)).collect();
    if !hurt.is_empty() {
        o["damage"] = Value::Object(hurt)
    }
    let mut out = Out { json: o, images: vec![] };
    if a.bool("image").unwrap_or(false) {
        out.images.push(view::pack(&difference::image(&x, &y), a, "difference x4".into())?)
    }
    Ok(out)
}
