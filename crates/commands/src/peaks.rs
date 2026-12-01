//! The waveform of media as numbers, and made again (aud-waveform).
use crate::*;
use pn_audio::Assets;
use pn_media::AudioAsset;
use std::sync::Arc;

/// Values of one call at most: two for every bin of every item.
const MOST: usize = 400;
const RATE: i64 = 48000;

/// Whether there is sound to speak of. Nothing is opened for it.
pub(crate) fn sounds(m: &MediaItem) -> Result<()> {
    ensure!(!m.offline && std::path::Path::new(&m.path).exists(), "'{}' is offline; relink it", m.name);
    ensure!(!m.info.audio.is_empty(), "'{}' has no sound", m.name);
    Ok(())
}
/// The first stream of sound of an item, or why there is none.
pub(crate) fn sound(app: &App, m: &MediaItem) -> Result<Arc<dyn AudioAsset>> {
    sounds(m)?;
    let all = &app.engine.sound.assets;
    let why = |e: String| anyhow!("cannot read the sound of {}: {e}", m.name);
    let a = all.get(m, 0, RATE as u32).ok_or_else(|| why(all.why(m, 0, RATE as u32).unwrap_or_else(|| "it cannot be opened".into())))?;
    // (opened on another thread; its samples are there when they are there)
    a.wait_ready(0).map_err(|e| why(format!("{e:#}")))?;
    Ok(a)
}
/// What is asked for of the items: their number, so that the answer is bounded.
pub(crate) fn asked(a: &Args, items: usize, rms: bool) -> Result<usize> {
    let per = 2 + rms as usize;
    ensure!(a.get("ids").is_some(), "fields=peaks takes ids: the media items whose sound is wanted");
    let n = a.u32("bins").unwrap_or(100) as usize;
    let values = if rms { "lowest, highest and RMS" } else { "lowest and highest" };
    ensure!(n * per * items <= MOST, "fields=peaks answers {MOST} values at most, {values} of every bin: {items} items of {n} bins are {}; bins={} fits, or fewer ids", n * per * items, (MOST / per / items.max(1)).max(1));
    Ok(n)
}
/// Lowest and highest sample of every bin, and its RMS when that is asked for; all channels together.
pub(crate) fn of(app: &App, m: &MediaItem, a: &Args, bins: usize, rms: bool) -> Result<Value> {
    let s = sound(app, m)?;
    let total = s.frames();
    let at = |k: &str, d: i64| -> Result<i64> {
        let Some(x) = a.f64(k) else { return Ok(d) };
        ensure!(x >= 0.0 && x * RATE as f64 <= total as f64 + 1.0, "{k}: {x} is not within '{}', which has {:.3} seconds of sound", m.name, total as f64 / RATE as f64);
        Ok(((x * RATE as f64).round() as i64).min(total))
    };
    let (from, to) = (at("from", 0)?, at("to", total)?);
    ensure!(to > from, "nothing to show: the range is empty");
    let secs = |n: i64| (n as f64 / RATE as f64 * 1e6).round() / 1e6;
    let ready = s.ready();
    if ready < to {
        // said, not guessed: it is made in the background
        let k = (ready as f64 / total.max(1) as f64 * 1000.0).round() / 1000.0;
        return Ok(json!({"not_yet": true, "ready": k, "note": "the sound is being made ready in the background; ask again"}));
    }
    let bins = bins.min((to - from) as usize);
    let edge = |i: usize| from + ((to - from) as i128 * i as i128 / bins as i128) as i64;
    let v: Vec<Vec<f64>> = (0..bins).map(|i| extent(&*s, edge(i), edge(i + 1), rms)).map(|e| e[..2 + rms as usize].iter().map(|x| (*x as f64 * 1e4).round() / 1e4).collect()).collect();
    let mut o = json!({"from_s": secs(from), "to_s": secs(to), "bins": v});
    let hurt: Vec<Value> = s.damage().iter().filter(|d| d.from < to && d.to > from).map(|d| json!([secs(d.from.max(from)), secs(d.to.min(to))])).collect();
    if !hurt.is_empty() {
        o["damaged"] = json!(hurt);
    }
    Ok(o)
}
/// Frames of a stored bin of the finest level.
const BIN: i64 = 256;
fn extent(s: &dyn AudioAsset, a: i64, b: i64, rms: bool) -> [f32; 3] {
    let ch = s.channels().max(1) as usize;
    let (mut e, mut sq) = ([f32::MAX, f32::MIN], 0f64);
    let mut take = |lo: f32, hi: f32| e = [e[0].min(lo), e[1].max(hi)];
    // whole bins from the waveform that is kept, what is left of them at both ends from the samples
    let (x, y) = ((a + BIN - 1).div_euclid(BIN), b.div_euclid(BIN));
    let parts = if x < y { [(a, x * BIN), (y * BIN, b)] } else { [(a, b), (b, b)] };
    for (from, to) in parts {
        let mut at = from;
        while at < to {
            let n = (to - at).min(4096) as usize;
            let mut buf = vec![0f32; n * ch];
            s.read(at, &mut buf);
            buf.iter().for_each(|v| take(*v, *v));
            sq += buf.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
            at += n as i64;
        }
    }
    if x < y {
        for c in 0..ch as u32 {
            let mut p = Vec::with_capacity((y - x) as usize);
            s.peaks(0, c, x, y, &mut p);
            p.iter().for_each(|v| take(v[0], v[1]));
            if rms {
                let mut r = Vec::with_capacity(p.len());
                s.rms(0, c, x, y, &mut r);
                sq += r.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() * BIN as f64;
            }
        }
    }
    [e[0], e[1], (sq / ((b - a).max(1) as f64 * ch as f64)).sqrt() as f32]
}
pub(crate) fn renew(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let ids: Vec<Id> = a.ids("ids", "media")?;
    ensure!(!ids.is_empty(), "ids is required: the media items whose sound is made again");
    let items: Vec<Arc<MediaItem>> = ids.iter().map(|i| p.media.get(i).cloned().with_context(|| format!("no media:{i}"))).collect::<Result<_>>()?;
    for m in &items {
        sounds(m)?;
    }
    if a.bool("dry_run") == Some(true) {
        return Ok(json!({"renew": items.iter().map(|m| json!({"media": format!("media:{}", m.id), "name": m.name})).collect::<Vec<_>>(), "dry_run": true}).into());
    }
    let all = &app.engine.sound.assets;
    let mut out = vec![];
    let mut done = std::collections::HashSet::new();
    for m in items.iter().filter(|m| done.insert(&m.path)) {
        let n = pn_media::forget_sound(std::path::Path::new(&m.path))?;
        all.renewed(&m.path);
        // begun at once, in the background
        for s in 0..m.info.audio.len() as u32 {
            let _ = all.get(m, s, RATE as u32);
        }
        out.push(json!({"media": format!("media:{}", m.id), "name": m.name, "thrown_away": n}));
    }
    Ok(json!({"renewed": out, "note": "it is made again in the background; tasks(op=list) shows it"}).into())
}
