//! `capture op=scan`: film from a scanner. Pounce drives no scanner; what one wrote (pictures that show the holes along the film) is held still
//! by the holes, and its optical track becomes sound under it.
use super::*;
use pn_vision::perforations::{ADVANCE_16, ADVANCE_35};

/// Rate of the sound that an optical track becomes.
const RATE: u32 = 48_000;

pub(in crate::tools) fn scan(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    ensure!(
        a.get("clips").is_some(),
        "Pounce drives no film scanner (its transport, lamp, focus and capture): no maker says how. Scan with the scanner's own program into numbered \
         DPX or TIFF pictures that show the holes along the edge of the film (overscan), media_import(paths, as_sequence=true, rate) them, put them on a \
         timeline, then capture(op=scan, clips) holds them still by the holes and makes sound of an optical track"
    );
    let seq = app.seq(a)?;
    let clips = a.need_clips("clips", app, &seq)?;
    let steady = a.bool("steady").unwrap_or(true);
    let sound = a.bool("sound");
    let track = match a.get("track") {
        None => None,
        Some(_) => {
            let t: Vec<f64> = a.get("track").and_then(Value::as_array).map(|v| v.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            ensure!(t.len() == 2 && 0.0 <= t[0] && t[0] < t[1] && t[1] <= 1.0, "track: [left, right], shares of the width from 0 to 1, left before right");
            Some([t[0], t[1]])
        }
    };
    let advance = a.i64("advance");
    ensure!(advance.is_none_or(|x| (0..=100).contains(&x)), "advance: frames by which the sound lies ahead of its picture, 0 to 100");
    ensure!(steady || sound != Some(false), "steady=false and sound=false: there is nothing to do");
    let mut o = json!({});
    if steady {
        let ids: Vec<String> = clips.iter().map(|id| cid(*id)).collect();
        let r = app.call(c, "stabilize", json!({"op": "analyze", "clips": ids, "mode": "perforations", "timeline": a.get("timeline")}))?;
        o["steady"] = r.json;
    }
    if sound != Some(false) {
        let mut heard = vec![];
        for id in &clips {
            match optical(app, c, a, &seq, *id, track, advance) {
                Ok(v) => heard.push(v),
                // (asked for: it fails; else it is said)
                Err(e) if sound.is_none() => heard.push(json!({"clip": cid(*id), "sound": Value::Null, "why": e.to_string()})),
                Err(e) => return Err(e),
            }
        }
        o["sound"] = json!(heard);
    }
    Ok(o.into())
}
/// The optical track of the footage of a clip, as a clip of sound linked under it.
fn optical(app: &App, c: &Ctx, a: &Args, seq: &SequenceRef, id: Id, track: Option<[f64; 2]>, advance: Option<i64>) -> Result<Value> {
    let s = Shot::open(app, seq, id)?;
    let n = s.f.src.frame_count();
    let part = Part { c, what: format!("reading the sound of {}", s.f.media.name), from: 0.0, to: 1.0 };
    let got = part.run(|ctl| pn_vision::perforations::sound(&s.f.src, 0, n - 1, track, ctl))?;
    part.report(1.0);
    let fps = s.f.fps();
    let advance = advance.unwrap_or(if got.rows >= 2 { ADVANCE_35 } else { ADVANCE_16 });
    // the sound beside a frame of the film belongs to the picture `advance` frames later; the file is as long as the pictures
    let ahead = (advance as f64 * got.pitch).round() as usize;
    let rows = (n as f64 * got.pitch).round() as usize;
    let mut x = vec![0.0f32; ahead.min(rows)];
    x.extend(got.samples.iter().take(rows - x.len()));
    x.resize(rows, 0.0);
    let long = n as f64 / fps;
    let x = pn_audio::dsp::resample::resample_mono(&x, got.rate / RATE as f64, (long * RATE as f64).round() as usize);
    let m = super::super::voices::recording(app, "Scans", &format!("{} sound", s.f.media.name), RATE, &x)?;
    let file = m.path.clone();
    let clip = s.clip.clone();
    ensure!(clip.speed == 1.0 && !clip.reverse && clip.remap.is_empty(), "clip:{id} is played at another speed: its sound is in the bin, beside its pictures");
    let (o, info) = app.mutate(a, "Sound of the film", |p| {
        let bin = p.media.get(&clip.media).map(|m| m.bin).unwrap_or_default();
        let media = p.add_media(MediaItem { bin, ..m.clone() });
        let (start, end) = (clip.start, clip.start + clip.dur);
        let sq = p.seq(seq.id).context("timeline")?;
        let free = |t: &Track| !t.locked && t.clips.iter().all(|x| x.end() <= start || x.start >= end);
        let to = match sq.audio.iter().find(|t| free(t)) {
            Some(t) => t.id,
            None => ed::add_track(p, seq.id, TrackKind::Audio, None, "")?,
        };
        let src = ed::SourceSpec { media, want_video: false, want_audio: true, src_in: Some(clip.src_in), src_out: Some(clip.src_in + clip.dur), ..Default::default() };
        let placed = ed::place(p, seq.id, &src, ed::PlaceMode::Overwrite, start, None, Some(to), None)?;
        let heard = *placed.audio.first().context("nothing was placed")?;
        ed::link(p, seq.id, &[id, heard])?;
        let sq = p.seq(seq.id).context("timeline")?;
        Ok(json!({"clip": cid(id), "sound": cid(heard), "media": mid(media), "track": sq.track_label(to)}))
    })
    .map_err(|e| super::super::produce::unmade(&[file.clone()], e))?;
    let mut o = o;
    o["read"] = json!({
        "track": [round(got.track[0], 4), round(got.track[1], 4)], "film": if got.rows >= 2 { "35 mm" } else { "16 mm" }, "advance_frames": advance,
        "rows_per_frame": round(got.pitch, 2), "samples_per_second": round(got.rate, 1), "frames_without_holes": got.unsteady,
    });
    o["path"] = json!(file);
    Ok(with(info, o))
}
