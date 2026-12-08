//! What a timeline says: the words of the media its sound comes from, where they fall, sentences, and where to cut between words.
use pn_base::*;
use pn_model::transcript::{is_wide, join};
use pn_model::*;
use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

/// A word where a timeline says it.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    /// Timeline time.
    pub start: Time,
    pub end: Time,
    pub text: String,
    pub confidence: f32,
    pub speaker: u32,
    /// `Word::estimated`.
    pub estimated: bool,
    /// Clip of this timeline (for compound clips: the compound clip).
    pub clip: Id,
    pub track: Id,
    /// Where it is spelled: media, stream, index in the transcript.
    pub media: Id,
    pub stream: u32,
    pub word: usize,
}
/// Timelines inside timelines that are looked into.
const DEPTH: u32 = 4;

/// Timeline time at which a clip plays source time `x`; None where it does not, backwards or frozen.
pub fn plays_at(c: &Clip, x: Time) -> Option<Time> {
    if c.freeze || c.reverse {
        return None;
    }
    if c.remap.len() > 1 {
        // in order: the first moment that has reached it
        if c.remap.windows(2).any(|w| w[1].src <= w[0].src) {
            return None;
        }
        let (mut lo, mut hi) = (c.start, c.end());
        while lo < hi {
            let mid = Time(lo.0 + (hi.0 - lo.0) / 2);
            if c.source_time(mid) < x { lo = mid + Time(1) } else { hi = mid }
        }
        return Some(lo);
    }
    if c.speed == 1.0 {
        return Some(c.start + (x - c.src_in));
    }
    Some(c.start + Time(((x - c.src_in).0 as f64 / c.speed).round() as i64))
}
/// Words of an enabled clip that it plays for the most part.
fn of_clip(p: &Project, t: &Track, c: &Clip, depth: u32, out: &mut Vec<Said>) {
    let place = |a: Time, b: Time| -> Option<(Time, Time)> {
        let (x, y) = (plays_at(c, a)?, plays_at(c, b)?);
        let (u, v) = (x.max(c.start), y.min(c.end()));
        (v > u && (v - u).0 * 2 >= (y - x).0).then_some((u, v))
    };
    let (lo, hi) = c.source_range();
    match c.kind {
        ClipKind::Media => {
            let Some(tr) = p.media.get(&c.media).and_then(|m| m.transcript(c.stream)) else { return };
            for i in tr.at(lo)..tr.words.len() {
                let w = &tr.words[i];
                if w.start >= hi {
                    break;
                }
                let Some((start, end)) = place(w.start, w.end) else { continue };
                let (text, confidence, speaker) = (w.text.clone(), w.confidence, w.speaker);
                out.push(Said { start, end, text, confidence, speaker, estimated: w.estimated, clip: c.id, track: t.id, media: c.media, stream: c.stream, word: i })
            }
        }
        ClipKind::Compound | ClipKind::Multicam if depth > 0 => {
            let Some(s) = p.seq(c.sequence) else { return };
            let mut inner = vec![];
            for (i, t) in s.audio.iter().enumerate() {
                if t.muted || c.kind == ClipKind::Multicam && i != c.angle as usize {
                    continue;
                }
                t.clips.iter().filter(|c| c.enabled && c.end() > lo && c.start < hi).for_each(|c| of_clip(p, t, c, depth - 1, &mut inner))
            }
            for w in inner {
                let Some((start, end)) = place(w.start, w.end) else { continue };
                out.push(Said { start, end, clip: c.id, track: t.id, ..w })
            }
        }
        _ => {}
    }
}
/// Everything a timeline says, in order. `heard`: without muted tracks (and only solo tracks when there are some). A word that sounds on two
/// tracks at once is one word.
pub fn said(p: &Project, s: &Sequence, heard: bool) -> Vec<Said> {
    let solo = s.audio.iter().any(|t| t.solo);
    let mut out = vec![];
    for t in s.audio.iter().filter(|t| !heard || !t.muted && (!solo || t.solo)) {
        t.clips.iter().filter(|c| c.enabled).for_each(|c| of_clip(p, t, c, DEPTH, &mut out))
    }
    out.sort_by_key(|w| (w.start, w.end, w.track));
    // the same sound twice: a frame apart is the same moment
    let near = s.rate.frame_dur().0.max(1);
    let mut seen: HashSet<(Id, usize, i64)> = HashSet::new();
    out.retain(|w| {
        let at = w.start.0 / near;
        let fresh = !(-1..=1).any(|d| seen.contains(&(w.media, w.word, at + d)));
        seen.insert((w.media, w.word, at));
        fresh
    });
    out
}
/// The words of a transcript, as if it were a timeline of its own.
pub fn of_transcript(media: Id, t: &Transcript) -> Vec<Said> {
    let say = |(i, w): (usize, &Word)| Said {
        start: w.start,
        end: w.end,
        text: w.text.clone(),
        confidence: w.confidence,
        speaker: w.speaker,
        estimated: w.estimated,
        clip: 0,
        track: 0,
        media,
        stream: t.stream,
        word: i,
    };
    t.words.iter().enumerate().map(say).collect()
}
pub fn text(words: &[Said]) -> String {
    join(words.iter().map(|w| w.text.as_str()))
}

// ------------------------------------------------------------------ sentences
/// Ends a sentence (with closing quotes and brackets behind it).
pub fn ends_sentence(text: &str) -> bool {
    let t = text.trim_end_matches(['”', '’', '"', '\'', '」', '』', '）', ')', '》']);
    match t.chars().last() {
        Some('。' | '！' | '？' | '!' | '?' | '…' | '．') => true,
        // an abbreviation or a number is not an end
        Some('.') => {
            let w = &t[..t.len() - 1];
            let initials = w.split('.').all(|p| p.chars().count() == 1 && p.chars().all(char::is_alphabetic));
            !(initials && (w.contains('.') || w.chars().all(char::is_uppercase)) || ["Mr", "Mrs", "Ms", "Dr", "St", "vs"].contains(&w))
        }
        _ => false,
    }
}
/// Ends a part of a sentence.
pub fn ends_clause(text: &str) -> bool {
    matches!(text.chars().last(), Some('，' | '；' | '：' | '、' | ',' | ';' | ':' | '—' | '–')) || ends_sentence(text)
}
/// A pause that ends a sentence even where nothing is written, and one that begins a paragraph.
pub const SENTENCE_PAUSE: Time = Time(FLICKS * 9 / 10);
pub const PARAGRAPH_PAUSE: Time = Time(FLICKS * 2);

/// Ranges of words that are sentences: they end with a mark, a long pause, or when somebody else speaks.
pub fn sentences(w: &[Said]) -> Vec<Range<usize>> {
    split(w, |a, b| ends_sentence(&a.text) || b.start - a.end >= SENTENCE_PAUSE || a.speaker != b.speaker)
}
/// Paragraphs: a longer pause, another speaker, another recording.
pub fn paragraphs(w: &[Said]) -> Vec<Range<usize>> {
    split(w, |a, b| b.start - a.end >= PARAGRAPH_PAUSE || a.speaker != b.speaker || a.media != b.media)
}
fn split(w: &[Said], ends: impl Fn(&Said, &Said) -> bool) -> Vec<Range<usize>> {
    let mut out = vec![];
    let mut from = 0;
    for i in 0..w.len() {
        if w.get(i + 1).is_none_or(|b| ends(&w[i], b)) {
            out.push(from..i + 1);
            from = i + 1
        }
    }
    out
}
/// The words that a sentence consists of for somebody who reads: runs of Latin words are separate, others belong together.
pub fn wide_text(w: &[Said]) -> bool {
    let (x, n) =
        w.iter().flat_map(|w| w.text.chars()).filter(|c| c.is_alphanumeric()).fold((0, 0), |(x, n), c| (x + is_wide(c) as usize, n + 1));
    x * 2 > n
}

// ------------------------------------------------------------------ cuts
/// Kept of the silence around a cut at the beginning or end of a clip, where no other word says how long the pause is.
const EDGE: Time = Time(FLICKS / 4);
/// Silence at the ends of a clip that is nothing without its words.
const SLIVER: Time = Time::SECOND;

/// The time that is taken out with a run of words: from the middle of the pause before it to the middle of the pause after it, so that what
/// remains is the mean of the two pauses. At the edge of a clip no more than a quarter of a second goes with the word.
pub fn cut_range(w: &[Said], r: &Range<usize>, clip: impl Fn(Id) -> Option<(Time, Time)>) -> (Time, Time) {
    let (first, last) = (&w[r.start], &w[r.end - 1]);
    // somebody else may speak on another track in between
    let before = w[..r.start].iter().rev().take(200).find(|p| p.clip == first.clip);
    let after = w[r.end..].iter().take(200).find(|n| n.clip == last.clip);
    let from = match before {
        Some(p) if p.end <= first.start => p.end + (first.start - p.end) / 2,
        Some(_) => first.start,
        None => clip(first.clip).map_or(first.start, |c| (first.start - EDGE).max(c.0)),
    };
    let to = match after {
        Some(n) if n.start >= last.end => last.end + (n.start - last.end) / 2,
        Some(_) => last.end,
        None => clip(last.clip).map_or(last.end, |c| (last.end + EDGE).min(c.1)),
    };
    // a clip that is hardly more than these words goes with them
    let whole = (before.is_none() && after.is_none() && first.clip == last.clip).then(|| clip(first.clip)).flatten();
    if let Some((a, b)) = whole.filter(|c| first.start - c.0 <= SLIVER && c.1 - last.end <= SLIVER) {
        return (a, b);
    }
    (from, to.max(from))
}
/// Runs of chosen words: neighbours on one clip that follow each other. A run never goes on over a cut, where other pictures may be between.
pub fn runs(w: &[Said], chosen: &[usize]) -> Vec<Range<usize>> {
    let mut v: Vec<usize> = chosen.iter().copied().filter(|i| *i < w.len()).collect();
    v.sort_unstable();
    v.dedup();
    let mut out: Vec<Range<usize>> = vec![];
    for i in v {
        match out.last_mut() {
            Some(r) if r.end == i && w[i].clip == w[i - 1].clip => r.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}
/// How many ends of what is chosen lie between two words of which nobody knows where they part (`Word::estimated`): a cut there may go through one of them.
pub fn guessed(w: &[Said], chosen: &[usize]) -> usize {
    let between = |i: usize| i > 0 && w.get(i).is_some_and(|b| { let a = &w[i - 1]; a.estimated && b.estimated && a.clip == b.clip && a.media == b.media && a.end >= b.start });
    runs(w, chosen).iter().flat_map(|r| [r.start, r.end]).filter(|i| between(*i)).count()
}
/// Tracks on which the time of a word is taken out: its own and those of linked clips that are there at the time.
pub fn tracks_of(s: &Sequence, clip: Id) -> Vec<Id> {
    let Some((t, _, c)) = s.find(clip) else { return vec![] };
    let mut out = vec![t.id];
    if c.link != 0 {
        out.extend(s.tracks().filter(|x| x.id != t.id && x.clips.iter().any(|k| k.link == c.link)).map(|x| x.id))
    }
    out
}
/// The time that goes with the chosen words, with its tracks. Where two people speak at once on two tracks, what goes for one goes for both; it
/// never reaches into a word of theirs that was not chosen.
pub fn parts(s: &Sequence, w: &[Said], chosen: &[usize]) -> Vec<(Time, Time, Vec<Id>)> {
    let at = |c: Id| s.clip(c).map(|c| (c.start, c.end()));
    let set: HashSet<usize> = chosen.iter().copied().collect();
    let mut v: Vec<(Time, Time, Vec<Id>)> = runs(w, chosen)
        .iter()
        .map(|r| {
            let (a, b) = cut_range(w, r, at);
            (a, b, tracks_of(s, w[r.start].clip))
        })
        .collect();
    v.sort_by_key(|r| (r.0, r.1));
    let mut out: Vec<(Time, Time, Vec<Id>)> = vec![];
    for (a, b, tracks) in v {
        match out.last_mut().filter(|l| a < l.1) {
            Some(l) => {
                l.1 = l.1.max(b);
                l.2.extend(tracks);
                l.2.sort_unstable();
                l.2.dedup()
            }
            None => out.push((a, b, tracks)),
        }
    }
    for (a, b, tracks) in &mut out {
        let mid = *a + (*b - *a) / 2;
        for (_, x) in w.iter().enumerate().filter(|(i, x)| !set.contains(i) && tracks.contains(&x.track)) {
            if x.end <= *a || x.start >= *b {
                continue;
            }
            if x.start + (x.end - x.start) / 2 < mid { *a = x.end } else { *b = x.start }
        }
    }
    out.retain(|r| r.1 > r.0);
    out
}
/// Takes ranges of time out of a timeline, the last one first, each on its tracks; `close` closes the gaps (G-97). Returns what was taken out,
/// on whole frames.
pub fn take_out(p: &mut Project, seq: Id, ranges: &[(Time, Time, Vec<Id>)], close: bool) -> Result<Vec<(Time, Time)>> {
    let rate = p.seq(seq).context("timeline")?.rate;
    let near = |t: Time| rate.from_frame(rate.to_frame_round(t));
    let mut v: Vec<(Time, Time, Vec<Id>)> = ranges.iter().map(|(a, b, t)| (near(*a), near(*b), t.clone())).filter(|r| r.1 > r.0).collect();
    v.sort_by_key(|r| (r.0, r.1));
    // rounding must not make neighbours overlap
    for i in 1..v.len() {
        v[i].0 = v[i].0.max(v[i - 1].1)
    }
    v.retain(|r| r.1 > r.0);
    // what follows moves once
    if close {
        edit::extract_ranges(p, seq, &v)?
    } else {
        for (a, b, tracks) in &v {
            edit::lift(p, seq, *a, *b, tracks)?
        }
    }
    Ok(v.into_iter().map(|r| (r.0, r.1)).collect())
}
/// A cut in the sound that is to be brought to the sample: what begins behind it (media, stream, source), on which track, and by how much.
struct Fine {
    track: Id,
    media: Id,
    stream: u32,
    /// Source time at which the piece in front of the cut ends, and at which the piece behind it begins (as cut on frames).
    ends: Time,
    begins: Time,
    tail: Time,
    head: Time,
    roll: Time,
}
/// Source time that a clip with one speed plays at a place of the timeline.
fn plays(c: &Clip, t: Time) -> Option<Time> {
    (c.kind == ClipKind::Media && c.media != 0 && !c.reverse && !c.freeze && c.remap.len() < 2).then(|| c.src_in + Time(((t - c.start).0 as f64 * c.speed).round() as i64))
}
/// As `take_out`, and what is heard is cut where it was meant, to the sample, where it can be: pictures are cut at frames and what is taken out is whole frames, so that
/// picture and sound stay in step; the part of a frame that is left over is shared by both ends of the cut, so that the sound is never further from the place than a
/// quarter of a frame (10.5 ms at 24). At the end of a clip there is nothing on the other side: the sound is cut there as it was meant.
pub fn take_out_sound(p: &mut Project, seq: Id, ranges: &[(Time, Time, Vec<Id>)], close: bool) -> Result<Vec<(Time, Time)>> {
    let s = p.seq(seq).context("timeline")?.clone();
    let (rate, f) = (s.rate, s.rate.frame_dur());
    let near = |t: Time| rate.to_frame_round(t);
    let mut v: Vec<(i64, i64, Time, Time, Vec<Id>)> = vec![];
    let mut fine: Vec<Fine> = vec![];
    for (a, b, tracks) in ranges {
        // what ends and begins there, of the sound that is meant
        let at = s.audio.iter().filter(|t| tracks.contains(&t.id)).find_map(|t| t.at(*a).or_else(|| t.at(*b)).map(|c| c.1));
        let starts = at.is_some_and(|c| (*a - c.start).abs() < f / 2);
        let ends = at.is_some_and(|c| (*b - c.end()).abs() < f / 2);
        let (x, y) = match (close, starts, ends) {
            // (at an end of a clip the frame on the side of what stays)
            (true, true, false) => (near(*a), rate.to_frame(*b)),
            (true, false, true) => (-rate.to_frame(-*a), near(*b)),
            (true, ..) => {
                let k = ((*b - *a).0 as f64 / f.0 as f64).round() as i64;
                (near(*a), near(*a) + k)
            }
            _ => (near(*a), near(*b)),
        };
        if y > x {
            v.push((x, y, *a, *b, tracks.clone()))
        }
    }
    v.sort_by_key(|r| (r.0, r.1));
    // rounding must not make neighbours overlap
    for i in 1..v.len() {
        v[i].0 = v[i].0.max(v[i - 1].1)
    }
    v.retain(|r| r.1 > r.0);
    for (x, y, a, b, tracks) in &v {
        let (fx, fy) = (rate.from_frame(*x), rate.from_frame(*y));
        for t in s.audio.iter().filter(|t| tracks.contains(&t.id)) {
            let whole = |c: &&ClipRef| c.start <= fx && c.end() >= fy;
            let Some(c) = t.clips.iter().find(whole) else { continue };
            let (Some(e), Some(g)) = (plays(c, fx), plays(c, fy)) else { continue };
            let (left, right) = (c.start < fx, c.end() > fy);
            let d = Time(((*a - fx).0 + (*b - fy).0) / 2);
            let mut z = Fine { track: t.id, media: c.media, stream: c.stream, ends: e, begins: g, tail: Time::ZERO, head: Time::ZERO, roll: Time::ZERO };
            match (close, left, right) {
                (true, true, true) => z.roll = d,
                (true, true, false) => z.tail = *a - fx,
                (true, false, true) => z.head = *b - fy,
                (false, ..) => (z.tail, z.head) = (if left { *a - fx } else { Time::ZERO }, if right { *b - fy } else { Time::ZERO }),
                _ => continue,
            }
            fine.push(z)
        }
    }
    let whole: Vec<(Time, Time, Vec<Id>)> = v.iter().map(|r| (rate.from_frame(r.0), rate.from_frame(r.1), r.4.clone())).collect();
    if close {
        edit::extract_ranges(p, seq, &whole)?
    } else {
        for (a, b, tracks) in &whole {
            edit::lift(p, seq, *a, *b, tracks)?
        }
    }
    for z in fine {
        let Some(q) = p.seq(seq) else { break };
        let Some(t) = q.audio.iter().find(|t| t.id == z.track) else { continue };
        let is = |c: &ClipRef| c.media == z.media && c.stream == z.stream;
        let close_to = |a: Time, b: Time| (a - b).abs() < Time(FLICKS / 2000);
        let behind = t.clips.iter().position(|c| is(c) && close_to(c.src_in, z.begins));
        let before = t.clips.iter().position(|c| is(c) && plays(c, c.end()).is_some_and(|x| close_to(x, z.ends)));
        let (head, tail) = (behind.map(|i| t.clips[i].id), before.map(|i| t.clips[i].id));
        let adjacent = behind.zip(before).is_some_and(|(b, a)| b == a + 1 && t.clips[a].end() == t.clips[b].start);
        match (head, tail) {
            (Some(h), _) if z.roll.0 != 0 && adjacent => {
                edit::nudge_sound(p, seq, &[h], z.roll, edit::SoundBy::Roll)?;
            }
            (Some(h), _) if z.head.0 != 0 => {
                edit::nudge_sound(p, seq, &[h], z.head, edit::SoundBy::Head)?;
            }
            (_, Some(t)) if z.tail.0 != 0 => {
                edit::nudge_sound(p, seq, &[t], z.tail, edit::SoundBy::Tail)?;
            }
            _ => {}
        }
        if z.head.0 != 0 && z.tail.0 != 0 && let Some(t) = tail {
            edit::nudge_sound(p, seq, &[t], z.tail, edit::SoundBy::Tail)?;
        }
    }
    Ok(whole.into_iter().map(|r| (r.0, r.1)).collect())
}
/// Transcripts of a project: media, transcript.
pub fn transcripts(p: &Project) -> impl Iterator<Item = (&Arc<MediaItem>, &Arc<Transcript>)> {
    let gone = p.trashed_bins();
    p.media.values().filter(move |m| !gone.contains(&m.bin)).flat_map(|m| m.heard().map(move |t| (m, t)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use proptest::prelude::*;
    pub fn ms(v: i64) -> Time {
        Time::from_scale(v, 1000)
    }
    /// Words of 300 ms, one every 500 ms from 100 ms on.
    pub fn transcript(words: &[&str]) -> Transcript {
        let w = |(i, t): (usize, &&str)| Word::new(ms(100 + i as i64 * 500), ms(400 + i as i64 * 500), t);
        Transcript { language: "en".into(), words: words.iter().enumerate().map(w).collect(), ..Default::default() }
    }
    /// One interview of a minute with picture and sound, linked, over `music` that must not be touched.
    pub fn kit(words: &[&str]) -> (Project, Id) {
        let r = FrameRate::new(25, 1);
        let mut p = Project::default();
        let info = |video: bool| MediaInfo {
            duration: Time::SECOND * 60,
            video: if video {
                vec![VideoStream {
                    codec: "h264".into(),
                    width: 64,
                    height: 64,
                    rate: r,
                    frames: 1500,
                    duration: Time::SECOND * 60,
                    par: 1.0,
                    ..Default::default()
                }]
            } else {
                vec![]
            },
            audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: Time::SECOND * 60, ..Default::default() }],
            ..Default::default()
        };
        let m = p.add_media(MediaItem {
            name: "talk".into(),
            path: "/talk.mov".into(),
            info: info(true),
            transcripts: vec![Arc::new(transcript(words))],
            ..Default::default()
        });
        let b = p.add_media(MediaItem { name: "music".into(), path: "/music.wav".into(), info: info(false), ..Default::default() });
        let link = p.new_id();
        let clip =
            |p: &mut Project, media, link| Arc::new(Clip { id: p.new_id(), media, link, dur: Time::SECOND * 60, ..Default::default() });
        let (v, a, c) = (clip(&mut p, m, link), clip(&mut p, m, link), clip(&mut p, b, 0));
        let mut track = |kind, c: ClipRef| Arc::new(Track { id: p.new_id(), kind, clips: vec![c], ..Default::default() });
        let (v, a, c) = (track(TrackKind::Video, v), track(TrackKind::Audio, a), track(TrackKind::Audio, c));
        let id = p.add_sequence(Sequence { rate: r, width: 64, height: 64, video: vec![v], audio: vec![a, c], ..Default::default() });
        p.active_sequence = id;
        assert_eq!(validate::validate(&p), Vec::<String>::new());
        (p, id)
    }
    #[test]
    fn words_follow_their_clips() {
        let (mut p, id) = kit(&["zero", "one", "two", "three", "four", "five"]);
        let s = p.seq(id).unwrap().clone();
        let w = said(&p, &s, true);
        assert_eq!((w.len(), w[2].text.as_str(), w[2].start, w[2].end), (6, "two", ms(1100), ms(1400)));
        assert_eq!(text(&w), "zero one two three four five");
        // head trimmed by a second and the clip moved to 2 s: words that are cut off for the most part are not said
        let a = s.audio[0].clips[0].id;
        {
            let c = p.clip_mut(id, a).unwrap();
            (c.src_in, c.start, c.dur, c.link) = (ms(1200), ms(2000), ms(1500), 0)
        }
        let s = p.seq(id).unwrap().clone();
        let w = said(&p, &s, true);
        assert_eq!(w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["two", "three", "four"]);
        assert_eq!((w[0].start, w[0].end, w[1].start), (ms(2000), ms(2200), ms(2400)));
        // twice as fast
        p.clip_mut(id, a).unwrap().speed = 2.0;
        let w = said(&p, p.seq(id).unwrap(), true);
        assert_eq!((w.len(), w[0].text.as_str(), w[1].start), (4, "two", ms(2200)));
        // a ramp: the clip plays source 0..3 s within 1 s, then 3..4 s within 1 s
        {
            let c = p.clip_mut(id, a).unwrap();
            (c.speed, c.start, c.dur) = (1.0, Time::ZERO, ms(2000));
            c.remap = vec![
                RemapPoint { t: ms(0), src: ms(0), interp: Interp::Linear, ..Default::default() },
                RemapPoint { t: ms(1000), src: ms(3000), interp: Interp::Linear, ..Default::default() },
                RemapPoint { t: ms(2000), src: ms(4000), interp: Interp::Linear, ..Default::default() },
            ]
        }
        let w = said(&p, p.seq(id).unwrap(), true);
        assert_eq!(w.len(), 6);
        assert!((w[3].start - Time(ms(1600).0 / 3)).abs() < Time(10), "{:?}", w[3]);
        // backwards nobody understands it
        p.clip_mut(id, a).unwrap().remap.clear();
        p.clip_mut(id, a).unwrap().reverse = true;
        assert!(said(&p, p.seq(id).unwrap(), true).is_empty());
    }
    #[test]
    fn muted_and_doubled_sound() {
        let (mut p, id) = kit(&["one", "two"]);
        let t = p.seq(id).unwrap().audio[0].id;
        // the same sound again on another track, half a frame later
        let mut c = (*p.seq(id).unwrap().audio[0].clips[0]).clone();
        (c.id, c.link, c.start) = (p.new_id(), 0, ms(20));
        let again = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() };
        p.seq_mut(id).unwrap().audio.push(Arc::new(again));
        assert_eq!(said(&p, p.seq(id).unwrap(), true).len(), 2);
        p.track_mut(id, t).unwrap().muted = true;
        let w = said(&p, p.seq(id).unwrap(), true);
        assert_eq!((w.len(), w[0].start), (2, ms(120)));
        assert_eq!(said(&p, p.seq(id).unwrap(), false).len(), 2);
    }
    #[test]
    fn compound_clips_say_what_is_inside() {
        let (mut p, id) = kit(&["one", "two", "three"]);
        let clips: Vec<Id> = p.seq(id).unwrap().tracks().flat_map(|t| &t.clips).map(|c| c.id).collect();
        let (_, inner) = edit::make_compound(&mut p, id, &clips[..2], "inside").unwrap();
        let _ = inner;
        let s = p.seq(id).unwrap().clone();
        let w = said(&p, &s, true);
        assert_eq!(text(&w), "one two three");
        assert!(s.clip(w[0].clip).unwrap().is_nested());
    }
    #[test]
    fn sentences_and_paragraphs() {
        let mut t = transcript(&["Dr.", "No", "said", "3.5.", "Yes!", "日出", "之前。", "我们", "走"]);
        for w in &mut t.words[7..] {
            w.start += Time::SECOND * 3;
            w.end += Time::SECOND * 3
        }
        let w = of_transcript(1, &t);
        let v: Vec<String> = sentences(&w).into_iter().map(|r| text(&w[r])).collect();
        assert_eq!(v, ["Dr. No said 3.5.", "Yes!", "日出之前。", "我们走"]);
        assert_eq!(paragraphs(&w).len(), 2);
        assert!(
            ends_sentence("（好。）") && ends_sentence("ok.”") && !ends_sentence("U.S.") && ends_clause("等等，") && !ends_clause("我")
        );
    }
    #[test]
    fn taking_words_out_closes_the_gap_and_leaves_the_music() {
        let (mut p, id) = kit(&["So,", "um,", "this", "is", "it."]);
        let s = p.seq(id).unwrap().clone();
        let music = s.audio[1].clips[0].clone();
        let w = said(&p, &s, true);
        let r = runs(&w, &[1]);
        assert_eq!(r, [1..2]);
        let at = |c: Id| s.clip(c).map(|c| (c.start, c.end()));
        let (a, b) = cut_range(&w, &r[0], at);
        assert_eq!((a, b), (ms(500), ms(1000)));
        let took = take_out(&mut p, id, &[(a, b, tracks_of(&s, w[1].clip))], true).unwrap();
        // 500 ms is frame 12.5
        assert_eq!(took, [(ms(520), ms(1000))]);
        let s = p.seq(id).unwrap().clone();
        assert_eq!(validate::validate(&p), Vec::<String>::new());
        assert_eq!(s.audio[1].clips, [music]);
        assert_eq!((s.video[0].clips.len(), s.audio[0].clips.len(), s.duration()), (2, 2, Time::SECOND * 60));
        assert_eq!(s.video[0].end(), Time::SECOND * 60 - ms(480));
        assert_eq!(text(&said(&p, &s, true)), "So, this is it.");
        // sync: picture and sound were cut alike
        for (v, a) in s.video[0].clips.iter().zip(&s.audio[0].clips) {
            assert_eq!((v.start, v.dur, v.src_in), (a.start, a.dur, a.src_in));
            assert_eq!(v.link, a.link)
        }
        // the first and last word of a clip take no more than a quarter second with them
        assert_eq!(cut_range(&w, &(0..1), at).0, Time::ZERO);
        assert_eq!(cut_range(&w, &(4..5), at).1, ms(2400) + EDGE);
    }
    #[test]
    fn two_people_on_two_tracks() {
        let (mut p, id) = kit(&["a0", "a1", "a2", "a3"]);
        // another recording at the same time: its words fall into the pauses of the first
        let mut t = transcript(&["b0", "b1", "b2", "b3"]);
        t.words.iter_mut().for_each(|w| (w.start, w.end) = (w.start + ms(320), w.end + ms(250)));
        let m = p.media.values().find(|m| m.name == "music").unwrap().id;
        p.media_mut(m).unwrap().transcripts = vec![Arc::new(t)];
        let s = p.seq(id).unwrap().clone();
        let w = said(&p, &s, true);
        assert_eq!(text(&w), "a0 b0 a1 b1 a2 b2 a3 b3");
        let at = |c: Id| s.clip(c).map(|c| (c.start, c.end()));
        // the pause of a1 is that between a0 and a2, whatever the other says
        assert_eq!(cut_range(&w, &(2..3), at), (ms(500), ms(1000)));
        let r = parts(&s, &w, &[2, 3]);
        // from the end of b0 to the beginning of a2: neither was chosen
        assert_eq!((r.len(), r[0].0, r[0].1, r[0].2.len()), (1, ms(650), ms(1100), 3));
        let took = take_out(&mut p, id, &r, true).unwrap();
        assert_eq!(took.len(), 1, "{took:?}");
        assert_eq!(text(&said(&p, p.seq(id).unwrap(), true)), "a0 b0 a2 b2 a3 b3");
        assert_eq!(validate::validate(&p), Vec::<String>::new());
    }
    proptest! {
        /// What goes lies in the pauses around the words within a frame; everything else is still said, in order and in sync.
        #[test]
        fn cuts_fall_into_gaps(len in prop::collection::vec((80i64..600, 0i64..700), 4..30), pick in prop::collection::vec(any::<bool>(), 30)) {
            let (mut p, id) = kit(&[]);
            let mut at = 0;
            let words: Vec<Word> = len.iter().enumerate().map(|(i, (d, g))| { at += g; let w = Word::new(ms(at), ms(at + d), &format!("w{i}")); at += d; w }).collect();
            let m = p.media.values().find(|m| m.name == "talk").unwrap().id;
            p.media_mut(m).unwrap().transcripts = vec![Arc::new(Transcript { language: "en".into(), words, ..Default::default() })];
            let s = p.seq(id).unwrap().clone();
            let fd = s.rate.frame_dur();
            let w = said(&p, &s, true);
            let chosen: Vec<usize> = (0..w.len()).filter(|i| pick[*i]).collect();
            let ranges = parts(&s, &w, &chosen);
            for (r, x) in runs(&w, &chosen).iter().zip(&ranges) {
                let lo = r.start.checked_sub(1).map_or(Time::ZERO, |i| w[i].end);
                let hi = w.get(r.end).map_or(Time::SECOND * 60, |n| n.start);
                prop_assert!(x.0 >= lo - fd && x.0 <= w[r.start].start + fd && x.1 >= w[r.end - 1].end - fd && x.1 <= hi + fd);
            }
            let took = take_out(&mut p, id, &ranges, true).unwrap();
            prop_assert!(validate::validate(&p).is_empty());
            let now = said(&p, p.seq(id).unwrap(), true);
            let gone: Time = took.iter().fold(Time::ZERO, |s, r| s + (r.1 - r.0));
            prop_assert_eq!(p.seq(id).unwrap().video[0].end(), Time::SECOND * 60 - gone);
            // words that were not chosen are there once each, unless a cut on the frame grid took half of a very short one
            let left: Vec<&str> = now.iter().map(|w| w.text.as_str()).collect();
            let want: Vec<&str> = w.iter().enumerate().filter(|(i, _)| !chosen.contains(i)).map(|x| x.1.text.as_str()).collect();
            let missing = want.iter().filter(|t| !left.contains(t)).count();
            prop_assert!(missing == 0, "{:?} {:?}", want, left);
        }
    }
    /// At the ends of a clip there is nothing on the other side: the sound begins and ends exactly where it was meant, the picture at the frame on the side of what stays, so
    /// that nothing of the sound is cut off and it never runs on beside a picture that has gone.
    #[test]
    fn sound_begins_and_ends_where_it_is_meant() {
        for (n, d) in [(24000, 1001), (25, 1), (60, 1)] {
            let rate = FrameRate::new(n, d);
            let f = rate.frame_dur();
            for (k, off) in [0.0131, 0.0217, 0.0333, 0.0389].into_iter().enumerate() {
                let (mut p, id) = kit(&["a"; 4]);
                let end = rate.from_frame(rate.to_frame(Time::SECOND * 60));
                {
                    let q = p.seq_mut(id).unwrap();
                    q.rate = rate;
                    for t in q.video.iter_mut().chain(&mut q.audio) {
                        Arc::make_mut(&mut Arc::make_mut(t).clips[0]).dur = end;
                    }
                }
                let q = p.seq(id).unwrap().clone();
                let tracks: Vec<Id> = q.video.iter().chain(&q.audio).filter(|t| t.clips.iter().any(|c| c.link != 0)).map(|t| t.id).collect();
                let (b, a) = (Time::from_secs(2.0 + off), Time::from_secs(50.0 + off));
                take_out_sound(&mut p, id, &[(Time::ZERO, b, tracks.clone()), (a, end, tracks)], true).unwrap();
                let s = p.seq(id).unwrap();
                let (v, w) = (&s.video[0].clips[0], &s.audio.iter().find(|t| t.clips.iter().any(|c| c.link != 0)).unwrap().clips[0]);
                let what = format!("{n}/{d}, {k}");
                assert!((w.src_in - b).abs() <= Time(64) && ((w.src_in + w.dur) - a).abs() <= Time(64), "{what}: {} to {} of {} to {}", w.src_in.secs(), (w.src_in + w.dur).secs(), b.secs(), a.secs());
                // (the picture begins at that frame or the one before, and ends at that frame or the one after)
                assert!(v.src_in <= b && b - v.src_in < f + Time(64) && v.src_in + v.dur >= a - Time(64) && (v.src_in + v.dur) - a < f + Time(64), "{what}: {} to {}", v.src_in.secs(), (v.src_in + v.dur).secs());
                assert!((v.start - v.src_in) - (w.start - w.src_in) == Time::ZERO || ((v.start - v.src_in) - (w.start - w.src_in)).abs() <= Time(64), "{what}: out of step");
            }
        }
    }
    /// The sound is cut to the sample where it is meant: never further from it than a quarter of a frame, never out of step with the picture, at every rate; the picture's
    /// edges are frames, and what is taken out is whole frames; without closing the gap, the sound is cut exactly.
    #[test]
    fn sound_is_cut_where_it_is_meant() {
        let mut worst = 0.0f64;
        for (n, d) in [(24000, 1001), (24, 1), (25, 1), (30, 1), (50, 1), (60, 1)] {
            for seed in 0..6u64 {
                let rate = FrameRate::new(n, d);
                let f = rate.frame_dur();
                let (mut p, id) = kit(&["a"; 4]);
                {
                    let q = p.seq_mut(id).unwrap();
                    q.rate = rate;
                    for t in q.video.iter_mut().chain(&mut q.audio) {
                        let c = Arc::make_mut(&mut Arc::make_mut(t).clips[0]);
                        c.dur = rate.from_frame(rate.to_frame(Time::SECOND * 60));
                    }
                }
                let tracks: Vec<Id> = { let q = p.seq(id).unwrap(); q.video.iter().chain(&q.audio).filter(|t| t.clips.iter().any(|c| c.link != 0)).map(|t| t.id).collect() };
                let mut x = seed * 7919 + 3;
                let mut r = || { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (x >> 33) as i64 };
                let mut ranges: Vec<(Time, Time, Vec<Id>)> = vec![];
                let mut at = 1_500i64;
                for _ in 0..8 {
                    let a = at + r() % 900;
                    let b = a + 200 + r() % 1800;
                    ranges.push((Time::from_scale(a * 1000 + r() % 1000, 1_000_000), Time::from_scale(b * 1000 + r() % 1000, 1_000_000), tracks.clone()));
                    at = b + 900;
                }
                for close in [true, false] {
                    let mut q = p.clone();
                    let took = take_out_sound(&mut q, id, &ranges, close).unwrap();
                    assert_eq!(took.len(), ranges.len());
                    assert!(took.iter().all(|t| t.0.0 % f.0 <= 1 && t.1.0 % f.0 <= 1), "whole frames: {took:?}");
                    let s = q.seq(id).unwrap();
                    let v = &s.video[0].clips;
                    let a = &s.audio.iter().find(|t| t.clips.iter().any(|c| c.link != 0)).unwrap().clips;
                    assert_eq!((v.len(), a.len()), (9, 9));
                    for (vv, aa) in v.iter().zip(a) {
                        let origin = |c: &Clip| c.start - c.src_in;
                        assert!((origin(vv) - origin(aa)).abs() <= Time(64), "out of step at {n}/{d}");
                        assert!(vv.start.0 % f.0 <= 1 && (vv.end().0 % f.0 <= 1 || f.0 - vv.end().0 % f.0 <= 1), "pictures are cut on frames");
                        assert!((vv.start - aa.start).abs() < f && (vv.end() - aa.end()).abs() < f);
                    }
                    for (k, (from, to, _)) in ranges.iter().enumerate() {
                        let (l, r) = (a[k].src_in + a[k].dur, a[k + 1].src_in);
                        let (e, g) = ((l - *from).secs().abs(), (r - *to).secs().abs());
                        let most = if close { f.secs() * 0.25 + 1e-4 } else { 1e-4 };
                        assert!(e <= most && g <= most, "{n}/{d} {close}: {e:.6} and {g:.6} of at most {most:.6}");
                        assert!(e <= 0.02 && g <= 0.02);
                        worst = worst.max(e.max(g));
                        if close {
                            assert_eq!(a[k].end(), a[k + 1].start, "no gap in the sound");
                            assert_eq!((took[k].1 - took[k].0).0 % f.0, 0);
                        }
                    }
                }
            }
        }
        assert!(worst > 0.008, "{worst}: what is asked is not what is easy");
    }
}
