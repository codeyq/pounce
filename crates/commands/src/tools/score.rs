//! `sound_library op=compose`: music for the film, made on this Mac (`pn_audio::score`), as long as the film is.
use super::*;
use pn_audio::score::{self, Style};
use pn_model::edit::{self as ed, PlaceMode, SourceSpec};
use std::path::{Path, PathBuf};

/// The name of the track that it lies on, and of the folder beside the project.
pub const TRACK: &str = "Music";
/// How loud it is where others are heard, dB.
const UNDER: f64 = -12.0;

/// What its file is called: by this it is known again.
fn name(st: &Style, seed: u32) -> String {
    format!("{} {} {seed}", st.en, st.zh)
}
/// A piece that was made here: which one of its style.
fn made(path: &str) -> Option<(&'static Style, u32)> {
    let (dir, stem) = (Path::new(path).parent()?.file_name()?.to_str()?, file_stem(path));
    (dir == TRACK).then_some(())?;
    // (one of another length has a number behind)
    score::STYLES.iter().find_map(|s| Some((s, stem.strip_prefix(&format!("{} {} ", s.en, s.zh))?.split([' ', '-']).next()?.parse().ok()?)))
}
/// Writes it beside the project; of a rehearsal among what goes by itself.
fn written(app: &App, a: &Args, st: &Style, seed: u32, x: &[[f32; 2]]) -> Result<PathBuf> {
    let file = format!("{}.wav", name(st, seed));
    if a.bool("dry_run") == Some(true) {
        let d = std::env::temp_dir().join(format!("pounce-sounds-{}", std::process::id())).join(TRACK);
        pn_base::ground::folder(&d)?;
        let f = d.join(file);
        pn_audio::offline::write_wav(&f, score::RATE, 2, 24, x.as_flattened())?;
        return Ok(f);
    }
    let dir = super::record::sound_dir(app, TRACK);
    pn_base::ground::folder(&dir)?;
    // a name that nobody takes meanwhile: two pieces composed at once are two files, and neither is written over the other while it is heard
    for _ in 0..100 {
        let f = pn_engine::job::free_path(&dir.join(&file));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&f) {
            Ok(_) => {
                pn_audio::offline::write_wav(&f, score::RATE, 2, 24, x.as_flattened())?;
                return Ok(f);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("cannot write {}", f.display())),
        }
    }
    bail!("cannot write the music: {} is taken again and again", dir.join(file).display())
}
pub(super) fn compose(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let n = a.need("style")?;
    let st = score::style(n).with_context(|| format!("style: there is no '{n}'. {}", score::STYLES.iter().map(|s| format!("{}: {}", s.id, s.about)).collect::<Vec<_>>().join("; ")))?;
    let place = a.bool("place") != Some(false);
    let seq = match app.seq(a) {
        // (music that is laid nowhere needs no timeline)
        Err(_) if !place && a.get("secs").is_some() && a.get("timeline").is_none() => Default::default(),
        s => s?,
    };
    let at = a.time("at", app, &seq)?.unwrap_or(Time::ZERO);
    let p = app.project();
    // the one that lies there is replaced: another one is tried
    let old: Vec<(Id, Id)> = seq.audio.iter().filter(|t| place && !t.locked).flat_map(|t| t.clips.iter().map(move |x| (t.id, x))).filter(|(_, x)| x.start == at && p.media.get(&x.media).is_some_and(|m| made(&m.path).is_some())).map(|(t, x)| (t, x.id)).collect();
    let gone: Vec<Id> = old.iter().map(|x| x.1).collect();
    let rest = seq.tracks().flat_map(|t| &t.clips).filter(|x| !gone.contains(&x.id)).map(|x| x.end()).max().unwrap_or(Time::ZERO);
    let long = |v: f64| (score::LENGTHS.0 as f64..=score::LENGTHS.1 as f64).contains(&v);
    let secs = match a.f64("secs") {
        Some(v) => {
            ensure!(long(v), "secs: music is from {} to {} s long", score::LENGTHS.0, score::LENGTHS.1);
            v
        }
        // as long as the film
        None => Some((rest - at).secs()).filter(|v| long(*v)).unwrap_or(30.0),
    };
    // (another one each time, until a number is said)
    let seed = a.i64("seed").map(|v| v as u32).unwrap_or_else(|| p.media.values().filter_map(|m| made(&m.path)).filter(|m| m.0.id == st.id).map(|m| m.1).max().unwrap_or(0) + 1);
    (c.progress)(0.1, "composing");
    let piece = score::compose(st, secs as f32, seed, a.f64("bpm").map(|v| v as f32));
    ensure!(!(c.cancelled)(), "cancelled");
    let f = written(app, a, st, seed, &piece.x)?;
    let item = pn_engine::import::item(&f)?;
    let len = item.info.audio.first().map(|x| x.duration).context("no sound")?;
    let about = json!({"style": st.id, "path": f, "seconds": (secs * 1000.0).round() / 1000.0, "bpm": (piece.bpm as f64 * 10.0).round() / 10.0, "key": piece.key, "seed": seed});
    let heard = |q: &Sequence| q.audio.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).any(|x| x.enabled && !gone.contains(&x.id) && x.start < at + len && x.end() > at);
    let volume = a.f64("volume").unwrap_or(if heard(&seq) { UNDER } else { 0.0 });
    let (placed, info) = app.mutate(a, "Add music", |p| {
        let b = super::produce::bin(p, TRACK);
        let media = p.add_media(MediaItem { bin: b, ..item.clone() });
        if !place {
            return Ok(json!({"media": mid(media)}));
        }
        if !gone.is_empty() {
            ed::remove_clips(p, seq.id, &gone, false, false)?
        }
        let free = |t: &Track| !t.locked && t.name == TRACK && t.clips.iter().all(|x| x.end() <= at || x.start >= at + len);
        let track = p.seq(seq.id).context("timeline")?.audio.iter().find(|t| free(t)).map(|t| t.id);
        let track = match track {
            Some(t) => t,
            None => ed::add_track(p, seq.id, TrackKind::Audio, None, TRACK)?,
        };
        let src = SourceSpec { media, want_video: false, src_in: Some(Time::ZERO), src_out: Some(len), ..Default::default() };
        let id = *ed::place(p, seq.id, &src, PlaceMode::Overwrite, at, None, Some(track), None)?.audio.first().context("the music was not placed")?;
        crate::value::set(&mut p.clip_mut(seq.id, id)?.audio, schemas::clip_audio(), "volume", &json!(volume), None, None)?;
        let s = p.seq(seq.id).context("timeline")?;
        Ok(json!({"media": mid(media), "clip": cid(id), "track": s.track_label(track), "volume": volume, "replaced": gone.iter().map(|i| cid(*i)).collect::<Vec<_>>()}))
    })
    .map_err(|e| super::produce::unmade(std::slice::from_ref(&f.to_string_lossy().to_string()), e))?;
    Ok(with(info, with(about, placed)).into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_piece_is_known_by_its_file() {
        for s in score::STYLES {
            let f = |n: &str, d: &str| format!("/x/{d}/{n}.wav");
            assert_eq!(made(&f(&name(s, 12), TRACK)).map(|m| (m.0.id, m.1)), Some((s.id, 12)));
            assert_eq!(made(&f(&format!("{} 2", name(s, 3)), TRACK)).map(|m| m.1), Some(3), "a second file of it");
            assert!(made(&f(&name(s, 12), "Elsewhere")).is_none() && made(&f("Song", TRACK)).is_none());
        }
    }
}
