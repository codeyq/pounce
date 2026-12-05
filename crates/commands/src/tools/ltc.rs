//! `media_analyze op=ltc`: the time code that a channel of the sound carries (SMPTE ST 12-1 LTC), kept as the start timecode of its recording on request
//! (media-ltc).
use super::*;
use pn_audio::Assets;
use pn_audio::analysis::timecode::{self, Reading};
use pn_audio::ltc::per_day;

const RATE: u32 = 48_000;
/// Seconds of every channel that are looked through for code when no channel is named.
const LOOK: i64 = 20;

/// The streams of an item, and of each its channels: the channel of the file `k` (from 1) is the `c`-th of stream `s`.
fn channel_of(m: &MediaItem, k: u32) -> Option<(u32, u32)> {
    let mut left = k.checked_sub(1)?;
    for (s, a) in m.info.audio.iter().enumerate() {
        if left < a.channels {
            return Some((s as u32, left));
        }
        left -= a.channels;
    }
    None
}
fn channels(m: &MediaItem) -> u32 {
    m.info.audio.iter().map(|a| a.channels).sum()
}
/// The sound of a stream, ready up to a frame (no further: a look at the first seconds does not wait for an hour).
fn asset(app: &App, m: &MediaItem, stream: u32, up_to: i64, c: &Ctx) -> Result<std::sync::Arc<dyn pn_media::AudioAsset>> {
    let all = &app.engine.sound.assets;
    let why = |e: String| anyhow!("cannot read the sound of {}: {e}", m.name);
    let a = all.get(m, stream, RATE).ok_or_else(|| why(all.why(m, stream, RATE).unwrap_or_else(|| "it cannot be opened".into())))?;
    a.wait_until(up_to.min(a.frames()), &|| (c.cancelled)()).map_err(|e| why(format!("{e:#}")))?;
    Ok(a)
}
/// What one channel says between two frames of the sound.
fn reading(app: &App, m: &MediaItem, channel: u32, from: i64, to: i64, c: &Ctx) -> Result<(Vec<pn_audio::ltc::Found>, Option<Reading>)> {
    let (s, k) = channel_of(m, channel).with_context(|| format!("channel {channel}: {} has {} channels of sound", m.name, channels(m)))?;
    let a = asset(app, m, s, to, c)?;
    let found = timecode::read(&*a, k, from, to, &|| (c.cancelled)());
    let r = timecode::understand(
        &found,
        RATE as f64,
        m.info.video.first().filter(|_| !m.info.is_still()).map(|v| v.rate),
        (from as f64, to.min(a.frames()) as f64),
    );
    Ok((found, r))
}
/// The rate that the start timecode of the item counts, and how many of its frames a word is; or why the code is not its timecode.
fn counts(m: &MediaItem, r: &Reading) -> std::result::Result<(FrameRate, i64), String> {
    if r.backwards {
        return Err("the code runs backwards: the sound was turned round, so it says no start".into());
    }
    let Some(own) = m.tc_rate() else { return Ok((r.rate, 1)) };
    if own == r.rate {
        return Ok((own, 1));
    }
    // a word is a pair of frames above 30 frames a second (ST 12-1:2008 § 9.1, § 12.1)
    if own.nominal() == 2 * r.rate.nominal() && own.is_ntsc() == r.rate.is_ntsc() {
        return Ok((own, 2));
    }
    Err(format!(
        "the code counts {} frames a second{}, the timecode of '{}' {}: set the generator to the rate of the camera, or media_set start_timecode by hand",
        rate_word(r.rate),
        if r.drop { " (drop frame)" } else { "" },
        m.name,
        rate_word(own)
    ))
}
fn rate_word(r: FrameRate) -> String {
    let f = r.fps();
    if (f - f.round()).abs() < 1e-9 {
        format!("{f:.0}")
    } else {
        format!("{:.3}", (f * 1000.0).round() / 1000.0).trim_end_matches('0').to_string()
    }
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let ids: Vec<Id> = a.ids("ids", "media")?;
    ensure!(!ids.is_empty(), "ids is required: the media whose sound carries time code (media:7, …)");
    crate::there::media(&p, &ids)?;
    for id in &ids {
        crate::peaks::sounds(p.media.get(id).with_context(|| format!("no media:{id}"))?)?;
    }
    let chosen = a.u32("channel");
    let (mut out, mut apply): (Vec<Value>, Vec<(Id, String, FrameRate, i64, bool)>) = (vec![], vec![]);
    for (n, id) in ids.iter().enumerate() {
        let m = p.media.get(id).with_context(|| format!("no media:{id}"))?;
        (c.progress)(n as f64 / ids.len() as f64, &format!("reading time code of {}", m.name));
        let rate = m.info.video.first().map_or(FrameRate::new(25, 1), |v| v.rate);
        let (f, t) = crate::there::range_of_media(a, m, rate)?;
        let (from, to) = (f.map_or(0, |t| t.to_scale(RATE as i64)), t.map_or(i64::MAX, |t| t.to_scale(RATE as i64)));
        let all = channels(m);
        let channel = match chosen {
            Some(k) => {
                ensure!(k >= 1 && k <= all, "channel {k}: {} has channels 1 to {all}", m.name);
                k
            }
            // the channel on which the most words are read in its first seconds
            None => {
                let mut best = (0, 0);
                for k in 1..=all {
                    let (found, _) = reading(app, m, k, from, from.saturating_add(LOOK * RATE as i64), c)?;
                    if found.len() > best.1 {
                        best = (k, found.len())
                    }
                }
                ensure!(
                    best.0 > 0,
                    "no time code was found on any of the {all} channels of {} in its first {LOOK} s; channel names one, and from where it is read",
                    m.name
                );
                best.0
            }
        };
        let (_, r) = reading(app, m, channel, from, to, c)?;
        let Some(r) = r else {
            bail!(
                "no time code was found on channel {channel} of {}; another channel (1 to {all}), or none: the one with code is looked for",
                m.name
            )
        };
        let secs = |x: f64| (x / RATE as f64 * 1e3).round() / 1e3;
        let mut o = json!({
            "media": mid(*id), "name": m.name, "channel": channel, "words": r.words,
            "rate": rate_word(r.rate), "drop_frame": r.drop, "rate_from": r.by,
            "direction": if r.backwards { "backwards" } else { "forwards" },
            "speed": (r.speed * 1e4).round() / 1e4,
            "dropouts": r.gaps.iter().map(|g| json!({"from": secs(g.from), "to": secs(g.to), "words": g.words})).collect::<Vec<_>>(),
            "jumps": r.jumps.iter().map(|j| json!({"at": secs(j.at), "expected": pn_audio::ltc::Word::of(j.expected, r.rate, r.drop).label(), "found": pn_audio::ltc::Word::of(j.found, r.rate, r.drop).label()})).collect::<Vec<_>>(),
        });
        match counts(m, &r) {
            Ok((tc, per)) => {
                let x = r.start * per as f64;
                let start = (x.round() as i64).rem_euclid(per_day(tc, r.drop));
                o["start_timecode"] = json!(tc.timecode(start, r.drop));
                // where the words begin between frames: 0 when the code was locked to the camera
                o["phase_frames"] = json!(((x - x.round()) * 100.0).round() / 100.0);
                if per == 2 {
                    o["pairs"] = json!(true)
                }
                apply.push((*id, m.name.clone(), tc, start, r.drop));
            }
            Err(why) => o["not_applied"] = json!(why),
        }
        crate::partial::tell(&o);
        out.push(o);
    }
    if a.bool("write") != Some(true) {
        return Ok(json!({"results": out}).into());
    }
    ensure!(!apply.is_empty(), "nothing to keep: {}", out.iter().filter_map(|o| o["not_applied"].as_str()).collect::<Vec<_>>().join("; "));
    let mut left = bound::Left::default();
    let r = app.mutate(a, "Timecode from LTC", |p| {
        let mut n = 0;
        for (id, name, tc, start, drop) in &apply {
            let Some(m) = left.media(p, *id, name) else { continue };
            m.set_start_tc(Some((*start, *drop)));
            // sound alone counts as the code does (pictures as they do, which `counts` made sure of)
            m.info.tc_rate.get_or_insert(*tc);
            n += 1;
        }
        left.some(n)
    });
    let (_, info) = bound::kept(r, || format!("The timecode was not kept with the media; what was read: {}", json!(out)))?;
    for o in &mut out {
        o["applied"] = json!(o.get("start_timecode").is_some())
    }
    let mut o = with(info, json!({"results": out}));
    left.say(&mut o);
    Ok(o.into())
}
