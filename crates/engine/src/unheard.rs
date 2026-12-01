//! Clips whose sound is not heard by their speed, in words (G5 of V-6, round 16): where it is set, and where it is delivered.
use pn_audio::heard::{self, Part};
use pn_model::*;

/// There is something that would be heard.
pub fn has_sound(p: &Project, c: &Clip) -> bool {
    match c.kind {
        ClipKind::Media => p.media.get(&c.media).is_some_and(|m| !m.info.audio.is_empty()),
        ClipKind::Compound | ClipKind::Multicam => p.seq(c.sequence).is_some_and(|s| s.audio.iter().any(|t| !t.clips.is_empty())),
        _ => false,
    }
}
fn times(v: f64) -> String {
    if v >= 10.0 { format!("{v:.0}") } else { format!("{:.3}", v).trim_end_matches('0').trim_end_matches('.').to_string() }
}
/// "at 40 times its speed, 00:00:02:00 to 00:00:03:00"
pub fn part(s: &Sequence, c: &Clip, x: &Part) -> String {
    let tc = |t| s.rate.timecode(s.rate.to_frame_round(t + s.start_tc), s.drop_frame);
    let ramp = c.remap.len() > 1;
    let v = format!("at {}{} times its speed", if ramp { if x.speed > 1.0 { "up to " } else { "down to " } } else { "" }, times(x.speed));
    if x.from <= c.start && x.to >= c.end() { format!("{v}, all of it") } else { format!("{v}, {} to {}", tc(x.from), tc(x.to)) }
}
/// What is not heard of a clip, and what would keep it. None: all of it is heard.
pub fn of_clip(p: &Project, s: &Sequence, c: &Clip) -> Option<String> {
    if !has_sound(p, c) {
        return None;
    }
    let all = heard::parts(c, s.rate);
    let first = all.iter().find(|x| x.silent).or(all.first())?;
    let n = all.len() - 1;
    let more = if n > 0 { format!(" (and {n} more part{})", if n == 1 { "" } else { "s" }) } else { String::new() };
    let why = if first.speed > 1.0 { "sound is followed up to 16 times" } else { "below 0.06 times it fades, below 0.02 it stands" };
    let keep = match first.instead {
        Some(o) => format!("preserve_pitch=false keeps it, {:.1} octaves {}", o.abs(), if o < 0.0 { "lower" } else { "higher" }),
        None if c.preserve_pitch => "with its pitch not kept it is not heard either".into(),
        None => "it would be heard at another speed, or without its pitch".into(),
    };
    Some(format!("the sound of clip:{} '{}' is {} {}{more}: {why}; {keep}", c.id, c.name, if first.silent { "silent" } else { "quieter" }, part(s, c, first)))
}
