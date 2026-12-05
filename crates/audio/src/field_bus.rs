//! Buses that are sound fields (aud-ambisonics; `audio_bus op=add format=ambisonic`). Decoding a sum is the sum of what was decoded, so that such a bus is
//! mixed where it is heard: it has the loudspeakers of what it goes into, and the tracks that go into it are decoded for these, whatever they are
//! themselves. Recorded fields and clips that are put into the field are where they are; any other clip is ahead, its left and right 30 degrees to either
//! side, which is what its two channels are on L and R. Strip, effects and meters of the bus are of its loudspeakers.
use crate::plan::{put_into_field, recorded_field};
use pn_base::{Id, Time};
use pn_model::{BedChannels, ChannelFormat, Clip, ClipKind, Project, Sequence, schemas};
use std::sync::Arc;

/// What a bus of a sound field is heard on.
fn loudspeakers(s: &Sequence, bus: Id) -> ChannelFormat {
    let mut id = bus;
    for _ in 0..=s.buses.len() {
        match s.bus(id) {
            Some(b) if b.feed.format == ChannelFormat::Ambisonic && !b.feed.sends_only && b.feed.out != 0 => id = b.feed.out,
            Some(b) if b.feed.format == ChannelFormat::Ambisonic => {
                return if b.feed.sends_only { ChannelFormat::Stereo } else { s.main_format };
            }
            Some(b) => return b.feed.format,
            None => break,
        }
    }
    ChannelFormat::Stereo
}
/// A track or bus goes into a sound field, also by way of other buses.
pub fn into_field(s: &Sequence, id: Id) -> bool {
    let mut at = s.feed(id);
    for _ in 0..=s.buses.len() {
        let Some(b) = at.filter(|f| !f.sends_only).and_then(|f| s.bus(f.out)) else { return false };
        if b.feed.format == ChannelFormat::Ambisonic {
            return true;
        }
        at = Some(&b.feed);
    }
    false
}
/// The timeline as it is played: without buses that are fields. None: it has none.
pub(crate) fn decoded(p: &Project, s: &Sequence) -> Option<Sequence> {
    if !s.buses.iter().any(|b| b.feed.format == ChannelFormat::Ambisonic) {
        return None;
    }
    let mut q = s.clone();
    for b in q.buses.iter_mut().filter(|b| b.feed.format == ChannelFormat::Ambisonic) {
        Arc::make_mut(b).feed.format = loudspeakers(s, b.id);
    }
    for t in &mut q.audio {
        let field = !t.feed.sends_only && s.bus(t.feed.out).is_some_and(|b| b.feed.format == ChannelFormat::Ambisonic);
        if !field || t.feed.channels != BedChannels::Panned {
            continue;
        }
        let (one, f) = (t.feed.format == ChannelFormat::Mono, loudspeakers(s, t.feed.out));
        let t = Arc::make_mut(t);
        // (what a mono track makes one channel stays one)
        for c in t.clips.iter_mut().filter(|c| one && c.channel_mode == 0 && !recorded_field(p, c)) {
            Arc::make_mut(c).channel_mode = 3;
        }
        t.feed.format = f;
    }
    Some(q)
}
/// What a clip that is nowhere in particular is in a field: ahead, as wide as two loudspeakers. (A timeline inside that has sound in its own field is not.)
pub(crate) fn ahead(p: &Project, c: &mut Arc<Clip>) {
    let fields = || p.seq(c.sequence).is_some_and(|q| crate::field_mix::heard(p, q).0 > 0);
    if put_into_field(p, c) || recorded_field(p, c) || matches!(c.kind, ClipKind::Compound | ClipKind::Multicam) && fields() {
        return;
    }
    let (a, s) = (&mut Arc::make_mut(c).audio, schemas::clip_audio());
    for (id, v) in [("field_on", 1.0), ("field_azimuth", 0.0), ("field_elevation", 0.0), ("field_spread", 60.0)] {
        a.clear_keys(s, id, Time::ZERO);
        let _ = a.set(s, id, [v, 0.0, 0.0, 0.0], None);
    }
}
