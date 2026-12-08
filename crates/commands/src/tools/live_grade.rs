//! color-live as a command (`capture op=live_grade`): a camera or a capture stick is a clip of a timeline of its own while it goes on, graded as any clip;
//! freeze, snapshot (a still on the same timeline with the same grade), LUT (the grade of the clip as a file, for a monitor or a box), hear (its sound).
use super::*;
use crate::doors::Door;
use crate::permit::{self, Thing};
use pn_model::edit::{PlaceMode, SourceSpec, place};

/// How long the clip of the input is, and a snapshot.
const LONG: i64 = 3600;
const SNAPSHOT: i64 = 5;

fn stamp() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    pn_base::sys::local_time(now).get(11..19).unwrap_or("").replace(':', "")
}
/// A name in the folder that nothing has.
fn free(dir: &std::path::Path, base: &str) -> std::path::PathBuf {
    (1..).map(|n| dir.join(if n == 1 { format!("{base}.tif") } else { format!("{base} {n}.tif") })).find(|p| std::fs::symlink_metadata(p).is_err()).unwrap_or_else(|| dir.join(format!("{base}.tif")))
}
fn state(app: &App) -> Value {
    let p = app.project();
    match app.engine.live_in.status() {
        Some(s) if !s.ended.is_empty() => json!({"on": true, "source": s.source, "error": s.ended, "poster": s.path, "clip": live_clip(app).map(|(_, c)| cid(c)), "timeline": live_clip(app).and_then(|(q, _)| p.seq(q).map(|s| s.name.clone()))}),
        Some(s) => json!({"on": true, "source": s.source, "frozen": s.frozen, "heard": s.heard, "pictures": s.pictures, "seconds": s.seconds, "poster": s.path,
            "clip": live_clip(app).map(|(_, c)| cid(c)), "timeline": live_clip(app).and_then(|(q, _)| p.seq(q).map(|s| s.name.clone()))}),
        None => json!({"on": false}),
    }
}
/// The clip of the input, and its timeline.
fn live_clip(app: &App) -> Option<(Id, Id)> {
    let path = app.engine.live_in.status()?.path;
    let p = app.project();
    p.sequences.values().find_map(|s| s.video.iter().flat_map(|t| &t.clips).find(|c| p.media_item(c.media).is_some_and(|m| m.path == path)).map(|c| (s.id, c.id)))
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    let live = &app.engine.live_in;
    let person = crate::doors::person(app, c);
    Ok(match a.str("action").unwrap_or("state") {
        "state" => state(app),
        "start" => {
            app.through(Door::Capture)?;
            ensure!(person, "only the person at this Mac opens a camera or a capture stick, in the window; an agent cannot, nor ask for it. Nothing was opened");
            let source = a.need("source")?.trim().to_string();
            ensure!(source.starts_with("camera:"), "source: a camera or a capture stick, camera:<id> (capture op=devices)");
            let cap = &app.engine.capture;
            ensure!(!cap.silent(), "inputs are off here: devices are not used (POUNCE_AUDIO=null)");
            permit::device(app, c, Thing::Camera, cap.fakes().is_some())?;
            let dir = super::record::sound_dir(app, "Live");
            pn_base::ground::folder(&dir)?;
            let poster = free(&dir, &format!("Live {}", stamp()));
            live.start(&source, cap.fakes().as_ref(), &poster)?;
            let m = match pn_engine::import::item(&poster) {
                Ok(m) => m,
                Err(e) => {
                    live.stop();
                    return Err(e);
                }
            };
            let name = format!("Live {}", source.trim_start_matches("camera:"));
            let made = app.mutate(a, "Live grade", |p| {
                let (w, h) = m.info.video.first().map_or((1920, 1080), |v| (v.width, v.height));
                let rate = p.seq(p.active_sequence).map_or(FrameRate::new(25, 1), |s| s.rate);
                let media = p.add_media(MediaItem { name: name.clone(), ..m.clone() });
                let track = Track { id: p.new_id(), name: "Live".into(), ..Default::default() };
                let tid = track.id;
                let seq = p.add_sequence(Sequence { name: "Live grade".into(), rate, width: w, height: h, video: vec![Arc::new(track)], ..Default::default() });
                let src = SourceSpec { media, want_video: true, want_audio: false, ..Default::default() };
                let placed = place(p, seq, &src, PlaceMode::Overwrite, Time::ZERO, Some(tid), None, Some(Time::SECOND * LONG))?;
                let clip = *placed.video.first().context("the input was not placed")?;
                p.active_sequence = seq;
                Ok((seq, clip))
            });
            if let Err(e) = made {
                live.stop();
                return Err(e);
            }
            state(app)
        }
        // what is open ends, whatever became of its clip in the history
        "stop" => {
            ensure!(live.status().is_some(), "no live input is graded: capture op=live_grade action=start");
            crate::doors::ends_recording(app, c, "")?;
            live.stop();
            state(app)
        }
        "hear" if a.bool("on") == Some(false) => {
            ensure!(live.status().is_some(), "no live input is graded: capture op=live_grade action=start");
            live.hear(None, None)?;
            state(app)
        }
        x @ ("freeze" | "snapshot" | "lut" | "hear") => {
            ensure!(live.status().is_some(), "no live input is graded: capture op=live_grade action=start");
            let (seq, clip) = live_clip(app).context("the clip of the live input is not there any more")?;
            match x {
                "freeze" => live.freeze(a.bool("on").unwrap_or(true))?,
                "snapshot" => {
                    let poster = std::path::PathBuf::from(live.status().context("no live input is graded: capture op=live_grade action=start")?.path);
                    let to = free(poster.parent().unwrap_or(std::path::Path::new("/")), &format!("Snapshot {}", stamp()));
                    live.keep(&to)?;
                    let m = pn_engine::import::item(&to)?;
                    let (id, _) = app.mutate(a, "Snapshot", |p| {
                        let s = p.seq(seq).context("the timeline of the live input is not there any more")?.clone();
                        let at = s.video.iter().flat_map(|t| &t.clips).map(|c| c.start + c.dur).max().unwrap_or(Time::ZERO);
                        let grade = s.clip(clip).context("the clip of the live input is not there any more")?.grade.clone();
                        let name = m.name.clone();
                        let media = p.add_media(m);
                        let track = s.video[0].id;
                        let src = SourceSpec { media, want_video: true, want_audio: false, ..Default::default() };
                        let placed = place(p, seq, &src, PlaceMode::Overwrite, at, Some(track), None, Some(Time::SECOND * SNAPSHOT))?;
                        let id = *placed.video.first().context("the snapshot was not placed")?;
                        let mut k = Clip::clone(p.seq(seq).and_then(|s| s.clip(id)).context("the snapshot was not placed")?);
                        (k.grade, k.name) = (grade, name);
                        // (its nodes are its own, with the same settings)
                        pn_model::edit::fresh_where_taken(p, &mut k);
                        *p.clip_mut(seq, id)? = k;
                        Ok(id)
                    })?;
                    let mut o = state(app);
                    o["snapshot"] = json!(cid(id));
                    return Ok(o);
                }
                "lut" => {
                    let mut x = json!({"op": "export", "clip": cid(clip), "path": a.need("path")?, "timeline": app.project().seq(seq).map(|s| s.name.clone())});
                    if let Some(o) = a.get("overwrite") {
                        x["overwrite"] = o.clone()
                    }
                    return app.call(c, "lut", x).map(|o| o.json);
                }
                _ => {
                    ensure!(person, "only the person at this Mac opens an input, in the window. Nothing was opened");
                    let cap = &app.engine.capture;
                    if !cap.silent() && a.str("device").is_some_and(|d| !d.trim().is_empty()) {
                        permit::device(app, c, Thing::Microphone, cap.fakes().is_some())?
                    }
                    live.hear(Some(a.str("device").unwrap_or("")), cap.fakes().as_ref())?
                }
            }
            state(app)
        }
        x => bail!("action: start, freeze, snapshot, lut, hear, stop or state, not {x}"),
    })
}
