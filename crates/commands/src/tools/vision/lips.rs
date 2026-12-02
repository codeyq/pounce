//! Mouths of the angles of a multicam clip, for who speaks (`multicam op=auto_switch`).
use super::*;
use pn_vision::frames::Ctl;
use pn_vision::lips::{self, Seen};

/// Pictures a second that are looked at.
const RATE: f64 = 12.5;

/// What a recording shows in these stretches of its time: (second of the recording, what is seen there).
pub(in crate::tools) fn seen(m: &Arc<MediaItem>, stream: u32, parts: &[(Time, Time)], ctl: &Ctl) -> Result<Vec<(f64, Seen)>> {
    let f = Footage::open(m, stream)?;
    let step = 1.max((f.fps() / RATE).round() as u32);
    let mut out: Vec<(f64, Seen)> = vec![];
    let all: f64 = parts.iter().map(|p| (p.1 - p.0).secs()).sum::<f64>().max(1e-6);
    let mut done = 0.0;
    for (from, to) in parts {
        let (a, b) = f.frames(*from, *to);
        let share = (to.secs() - from.secs()) / all;
        let sub = Ctl { progress: &|x| (ctl.progress)(done + share * x), cancelled: ctl.cancelled };
        for (frame, s) in lips::lips(&f.src, a, b, step, f.view(), &sub)? {
            out.push((f.secs(frame), s))
        }
        done += share;
    }
    f.same()?;
    Ok(out)
}
