//! `render op=live`: a photo that moves, as phones make them: a picture of the film, and a short movie around it that says it belongs to it.
use super::*;
use pn_media::{ImageFormat, moving_photo as live};

/// Seconds.
const LONG: f64 = 3.0;

pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let at = seq.rate.snap_down(a.time("at", app, &seq)?.unwrap_or_else(|| app.playhead(&seq)));
    ensure!(seq.duration().0 > 0 && at < seq.duration(), "{} is not in the film", tc(&seq, at));
    let dur = a.dur("dur", seq.rate)?.map_or(LONG, |d| d.secs());
    ensure!((1.0..=10.0).contains(&dur), "dur: from 1 to 10 seconds, not {dur:.2}");
    // as much before as after; at an end of the film what is missing comes from the other side
    let (dur, end) = (Time::from_secs(dur).min(seq.duration()), seq.duration());
    let from = seq.rate.snap_down((at - dur / 2).clamp(Time::ZERO, end - dur));
    let to = (from + seq.rate.snap(dur)).min(end);
    ensure!((to - from).secs() >= 0.5, "the film is too short for a photo that moves");
    let path = abs_path(a.need("path")?);
    let (photo, movie) = (path.with_extension("jpg"), path.with_extension("mov"));
    for f in [&photo, &movie] {
        crate::files::may_put(app, a, f)?
    }
    let id = pn_model::new_uuid().to_uppercase();
    let pair = [&id[..8], &id[8..12], &id[12..16], &id[16..20], &id[20..32]].join("-");
    // the picture as large as the film, the movie no larger than phones make it
    let k = (1920.0 / seq.width.max(seq.height) as f64).min(1.0);
    let even = |n: u32| ((n as f64 * k / 2.0).round() as u32 * 2).max(2);
    let o = pn_render::RenderOpts { output: Some("srgb".into()), exact: true, ..pn_render::RenderOpts::new(seq.width, seq.height) };
    let img = pn_gpu::autorelease(|| app.engine.render_frame(&seq, at, &o))?;
    let bytes = live::with_pair(&pn_media::encode_image(&img, ImageFormat::Jpeg, 0.95)?, &pair);
    if a.bool("dry_run") == Some(true) {
        return Ok(json!({"photo": photo, "movie": movie, "seconds": (to - from).secs()}).into());
    }
    let mut v = json!({
        "op": "add", "path": movie, "from": format!("{}f", seq.rate.to_frame(from)), "to": format!("{}f", seq.rate.to_frame(to)), "timeline": format!("timeline:{}", seq.id),
        "settings": {"kind": "movie", "codec": "h264", "width": even(seq.width), "height": even(seq.height), "quality": 0.75, "audio": "aac", "metadata": [[live::PAIR, pair], [live::STILL, format!("{:.4}", (at - from).secs())]]},
    });
    if a.bool("overwrite") == Some(true) {
        v["overwrite"] = json!(true)
    }
    crate::files::put(app, a, &photo, &bytes)?;
    let j = super::render::add(app, &Args::new(v)?)?.json;
    Ok(json!({"photo": photo, "movie": movie, "job": j["job"], "seconds": (to - from).secs(), "note": "the two files belong together: the movie is there when the job is done"}).into())
}
