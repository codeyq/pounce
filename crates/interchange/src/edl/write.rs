use super::{AUX, BLACK, C_CUT, C_RATE, C_REEL, C_SPEED, C_START, REEL_LEN, speed};
use crate::audit::{Feature, inventory};
use crate::cdl;
use crate::clock::Clock;
use crate::exact::on_grid;
use crate::labels;
use crate::notes::{Notes, Outcome};
use crate::transitions::{display_name, is_dissolve, is_wipe};
use crate::walk::{Joint, joint_frames, joints, place};
use pn_base::*;
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const CARRIED: &[Feature] = &[
    Feature::StartTimecode,
    Feature::TimelineMarkers,
    Feature::MarkerColors,
    Feature::AudioTracks,
    Feature::ClipNotes,
    Feature::Speed,
    Feature::Reverse,
    Feature::Freeze,
    Feature::Dissolves,
    Feature::Wipes,
    Feature::OtherTransitions,
    Feature::AudioCrossfades,
    Feature::TransitionPlacement,
];
/// Audio channels of the format.
const CHANNELS: usize = 4;
const MAX_EVENTS: usize = 999;
const LONGEST_EFFECT: i64 = 255;

#[derive(Copy, Clone, Debug, PartialEq)]
enum Kind {
    Cut,
    Dissolve(i64),
    Wipe(i64),
}
/// A reel with a range of its frames.
#[derive(Clone, Debug, PartialEq)]
struct Reel {
    name: String,
    clip: String,
    frames: (i64, i64),
    drop: bool,
}
/// One edit on one channel, record times in frames of the timeline.
#[derive(Clone, Debug, PartialEq)]
struct Edit {
    kind: Kind,
    /// What a dissolve or wipe comes from; None = black.
    from: Option<Reel>,
    to: Reel,
    comments: Vec<String>,
    rec: (i64, i64),
    link: Id,
}

/// (file name suffix, text) per video track with clips; `only` selects one track.
pub(crate) fn write(p: &Project, s: &Sequence, only: Option<Id>, notes: &mut Notes) -> Result<Vec<(String, String)>> {
    let carried: Vec<Feature> = CARRIED.iter().copied().chain([Feature::Grades]).collect();
    inventory(p, s, false).report(&carried, Outcome::Dropped, notes);
    let mut w = Writer { p, s, reels: BTreeMap::new(), notes };
    let sound: Vec<(usize, Vec<Edit>)> = s.audio.iter().take(CHANNELS).enumerate().map(|(i, t)| (i + 1, w.edits(t))).collect();
    if let Some(t) = s.audio.iter().skip(CHANNELS).find(|t| !t.clips.is_empty()) {
        w.notes.dropped("audio tracks above A4", &t.name);
    }
    let picture: Vec<(usize, &TrackRef)> =
        s.video.iter().enumerate().filter(|(_, t)| !t.clips.is_empty() && only.is_none_or(|o| o == t.id)).collect();
    ensure!(only.is_none() || !picture.is_empty(), "the chosen video track is empty or does not exist");
    if picture.is_empty() {
        return Ok(vec![(String::new(), w.list(vec![], sound))]);
    }
    let many = picture.len() > 1;
    let mut sound = Some(sound);
    let mut out = vec![];
    for (i, t) in picture {
        let video = w.edits(t);
        let text = w.list(video, sound.take().unwrap_or_default());
        out.push((if many { format!(".V{}", i + 1) } else { String::new() }, text));
    }
    Ok(out)
}
struct Writer<'a> {
    p: &'a Project,
    s: &'a Sequence,
    reels: BTreeMap<Id, String>,
    notes: &'a mut Notes,
}
impl Writer<'_> {
    /// At most eight characters, different for different reels. Media without a reel is "AX", told apart by its file.
    fn reel(&mut self, c: &Clip) -> String {
        let Some(m) = self.p.media_item(c.media).filter(|_| c.kind == ClipKind::Media) else { return AUX.into() };
        if let Some(n) = self.reels.get(&m.id) {
            return n.clone();
        }
        let reel = m.info.reel.as_str();
        let clean: String =
            reel.chars().filter(|c| c.is_ascii_alphanumeric() || "_-".contains(*c)).collect::<String>().to_ascii_uppercase();
        let mut name: String = clean.chars().take(REEL_LEN).collect();
        if name.is_empty() {
            name = AUX.into();
        } else {
            let taken = |n: &str| {
                [AUX, BLACK].contains(&n)
                    || self.reels.iter().any(|(m, x)| x == n && self.p.media_item(*m).is_some_and(|m| m.info.reel != reel))
            };
            for n in 1.. {
                if !taken(&name) {
                    break;
                }
                let tail = format!("{n:02}");
                name = clean.chars().take(REEL_LEN - tail.len().min(REEL_LEN)).collect::<String>() + &tail;
            }
        }
        self.reels.insert(m.id, name.clone());
        name
    }
    /// The edits of one track. Under a transition the incoming event starts where the transition does, as the format defines it.
    fn edits(&mut self, t: &Track) -> Vec<Edit> {
        let rate = self.s.rate;
        let joints = joints(t);
        let plays = |i: Option<usize>| i.is_none_or(|i| t.clips[i].enabled);
        let mut out: Vec<Edit> = vec![];
        for (i, c) in t.clips.iter().enumerate().filter(|(_, c)| c.enabled && c.kind != ClipKind::Adjustment) {
            let head = joints.iter().find(|j| j.right == Some(i)).filter(|j| plays(j.left));
            let tail = joints.iter().find(|j| j.left == Some(i)).filter(|j| plays(j.right));
            let rec = (
                rate.to_frame_round(c.start) - head.map_or(0, |j| joint_frames(j, rate).0),
                rate.to_frame_round(c.end()) - tail.map_or(0, |j| joint_frames(j, rate).0),
            );
            let at = place(self.s, t, c);
            let to = self.source(c, rec, &at, true);
            let mut comments = self.motion(c, &to, rec, &at);
            comments.extend(self.describe(c, &to.name));
            if t.kind == TrackKind::Video {
                comments.extend(self.color(c, &at));
            }
            let mut e = Edit { kind: Kind::Cut, from: None, comments, to, rec, link: c.link };
            if let Some(j) = head {
                e.from = j.left.map(|l| self.source(&t.clips[l], (rec.0, rec.0), &at, false));
                self.effect(&mut e, j, &at);
            }
            let end = e.to.clone();
            if rec.1 > rec.0 {
                out.push(e);
            }
            // fading out is a dissolve to black
            if let Some(j) = tail.filter(|j| j.right.is_none()) {
                let n = joint_frames(j, rate).0;
                let from = Some(Reel { frames: (end.frames.1, end.frames.1), ..end });
                let black = Reel { name: BLACK.into(), clip: String::new(), frames: (0, n), drop: false };
                let mut e = Edit { kind: Kind::Cut, from, to: black, comments: vec![], rec: (rec.1, rec.1 + n), link: 0 };
                self.effect(&mut e, j, &at);
                out.push(e);
            }
        }
        out
    }
    /// The grade, as far as a CDL says it.
    fn color(&mut self, c: &Clip, at: &str) -> Vec<String> {
        let Some(g) = &c.grade else { return vec![] };
        let d = cdl::of(g);
        // (layers that are off change nothing, and what a CDL cannot say is left out with the rest)
        let layers = g.layers.iter().any(|l| g.node(*l).is_some_and(|n| n.enabled));
        if !cdl::exact(g) {
            self.notes.approximated("grades: only what a CDL can say is written (ASC_SOP, ASC_SAT)", at);
        } else if layers {
            self.notes.approximated("layers of grades: as one correction (ASC_SOP, ASC_SAT)", at);
        }
        if d == cdl::Cdl::default() {
            return vec![];
        }
        vec![format!("* ASC_SOP: {}", cdl::sop(&d)), format!("* ASC_SAT: {}", cdl::number(d.sat))]
    }
    fn effect(&mut self, e: &mut Edit, j: &Joint, at: &str) {
        let (before, after) = joint_frames(j, self.s.rate);
        let n = before + after;
        let audio = j.tr.kind == crate::transitions::AUDIO_FADE;
        e.kind = if is_wipe(&j.tr.kind) { Kind::Wipe(n) } else { Kind::Dissolve(n) };
        if !is_wipe(&j.tr.kind) && !is_dissolve(&j.tr.kind) && !audio {
            self.notes.approximated("transitions that are neither dissolves nor wipes: other applications see dissolves", at);
        }
        if n > LONGEST_EFFECT {
            self.notes.approximated("transitions longer than 255 frames: some readers refuse them", at);
        }
        e.comments.push(format!("* EFFECT NAME: {}", display_name(&j.tr.kind).to_uppercase()));
        if before > 0 && j.left.is_some() && j.right.is_some() {
            e.comments.push(format!("* {C_CUT}: {before}"));
        }
    }
    /// The reel frames behind a record range, counted at the timeline rate on the source's timecode.
    fn source(&mut self, c: &Clip, rec: (i64, i64), at: &str, report: bool) -> Reel {
        let rate = self.s.rate;
        let info = self.p.media_item(c.media).filter(|_| c.kind == ClipKind::Media).map(|m| &m.info);
        let clock = info.map_or(Clock::new(rate, false, 0), |i| Clock::of_media(i, rate));
        let speed = speed_of(c).abs();
        let len = if c.freeze { 1 } else { ((rec.1 - rec.0) as f64 * speed).round() as i64 };
        let low = match c.remap.len() > 1 && !c.freeze {
            true => c.source_time(rate.from_frame(rec.0)).min(c.source_time(rate.from_frame(rec.1))),
            false if c.freeze => c.src_in,
            false if c.reverse => c.src_in + (c.end() - rate.from_frame(rec.1)).mul_f64(speed),
            false => c.src_in + (rate.from_frame(rec.0) - c.start).mul_f64(speed),
        };
        let mixed = info.and_then(|i| i.video.first()).is_some_and(|v| v.rate != rate && v.rate.num > 0);
        if report && mixed {
            self.notes.approximated("sources of another frame rate: their timecode is counted at the timeline rate", at);
        }
        if report && !on_grid(rate, low) {
            self.notes.approximated("source in points between frames: rounded", at);
        }
        let first = (clock.start + rate.to_frame_round(low)).max(0);
        Reel { name: self.reel(c), clip: c.name.clone(), frames: (first, first + len), drop: clock.drop }
    }
    fn motion(&mut self, c: &Clip, to: &Reel, rec: (i64, i64), at: &str) -> Vec<String> {
        let rate = self.s.rate;
        let line = |text: &str| format!("M2   {:<8} {text:>8}                {}", to.name, Clock::new(rate, to.drop, 0).label(to.frames.0));
        if c.freeze {
            return vec![line("000.0")];
        }
        if c.remap.len() > 1 {
            self.notes.approximated("speed ramps: the average speed is written", at);
        }
        let speed = speed_of(c);
        if speed == 1.0 {
            return vec![];
        }
        let text = speed::m2(speed, rate);
        let mut out = vec![line(&text)];
        // written out when the two rounded values would not lead back to it
        let decimals = text.split('.').nth(1).map_or(0, str::len) as u32;
        if speed::recover(text.parse().unwrap_or(0.0), decimals, to.frames.1 - to.frames.0, rec.1 - rec.0, rate) != speed {
            out.push(format!("* {C_SPEED}: {speed}"));
        }
        out
    }
    fn describe(&self, c: &Clip, reel: &str) -> Vec<String> {
        let mut out = vec![];
        if !c.name.is_empty() {
            out.push(format!("* FROM CLIP NAME: {}", one_line(&c.name)));
        }
        if let Some(m) = self.p.media_item(c.media).filter(|_| c.kind == ClipKind::Media) {
            out.push(format!("* SOURCE FILE: {}", one_line(if m.path.is_empty() { &m.name } else { &m.path })));
            if !m.info.reel.is_empty() && m.info.reel != reel {
                out.push(format!("* {C_REEL}: {}", one_line(&m.info.reel)));
            }
        }
        out.extend(c.note.lines().filter(|l| !l.trim().is_empty()).map(|l| format!("* COMMENT: {}", one_line(l))));
        out
    }
    fn list(&mut self, video: Vec<Edit>, audio: Vec<(usize, Vec<Edit>)>) -> String {
        let (s, clock) = (self.s, Clock::of(self.s));
        let mut events = self.merge(video, audio);
        events.sort_by_key(|(set, e)| (e.rec.0, e.rec.1, set.first().copied()));
        if events.len() > MAX_EVENTS {
            self.notes.approximated("more than 999 events: some readers refuse them", &s.name);
        }
        let mut markers = self.markers().into_iter().peekable();
        if events.is_empty() && markers.peek().is_some() {
            self.notes.dropped("markers of a timeline without clips", &s.name);
        }
        let mut out = vec![
            format!("TITLE: {}", one_line(&s.name)),
            format!("FCM: {}", if clock.drop { "DROP FRAME" } else { "NON-DROP FRAME" }),
            String::new(),
        ];
        for (i, (channels, e)) in events.iter().enumerate() {
            let (field, aud) = channel_field(channels);
            let line = |r: &Reel, kind: &str, n: &str, rec: (i64, i64)| {
                let src = Clock::new(s.rate, r.drop, 0);
                format!(
                    "{:03}  {:<8} {field:<5} {kind:<4} {n:>3} {} {} {} {}",
                    i + 1,
                    r.name,
                    src.label(r.frames.0),
                    src.label(r.frames.1),
                    clock.label(rec.0),
                    clock.label(rec.1)
                )
            };
            let n = match e.kind {
                Kind::Cut => 0,
                Kind::Dissolve(n) | Kind::Wipe(n) => n,
            };
            if e.kind == Kind::Cut {
                out.push(line(&e.to, "C", "", e.rec));
            } else {
                let black = Reel { name: BLACK.into(), clip: String::new(), frames: (0, 0), drop: false };
                out.push(line(e.from.as_ref().unwrap_or(&black), "C", "", (e.rec.0, e.rec.0)));
                out.push(line(&e.to, if matches!(e.kind, Kind::Wipe(_)) { "W001" } else { "D" }, &format!("{n:03}"), e.rec));
            }
            out.extend(aud);
            if let Some(from) = e.from.as_ref().filter(|f| !f.clip.is_empty()) {
                out.push(format!("* FROM CLIP NAME: {}", one_line(&from.clip)));
            }
            // in an event with two sources the clip described is the one faded to
            let two = e.kind != Kind::Cut;
            out.extend(e.comments.iter().map(|c| if two { c.replacen("* FROM CLIP NAME", "* TO CLIP NAME", 1) } else { c.clone() }));
            if i == 0 {
                out.push(format!("* {C_RATE}: {}", String::from(s.rate)));
                out.push(format!("* {C_START}: {}", clock.label(0)));
            }
            let last = i + 1 == events.len();
            while let Some((at, color, name)) = markers.next_if(|m| last || m.0 < e.rec.1) {
                let color = if color == LabelColor::None { "WHITE".into() } else { labels::id(color).to_uppercase() };
                out.push(format!("* LOC: {} {color:<7} {}", clock.label(at), one_line(&name)));
            }
            out.push(String::new());
        }
        out.join("\r\n") + "\r\n"
    }
    /// Edits that are the same on several channels are one event.
    fn merge(&mut self, video: Vec<Edit>, audio: Vec<(usize, Vec<Edit>)>) -> Vec<(BTreeSet<usize>, Edit)> {
        let mut events: Vec<(BTreeSet<usize>, Edit)> = vec![];
        let mut by_link: HashMap<Id, Vec<usize>> = HashMap::new();
        let mut apart = 0;
        for (ch, e) in video.into_iter().map(|e| (0, e)).chain(audio.into_iter().flat_map(|(i, l)| l.into_iter().map(move |e| (i, e)))) {
            let group = by_link.entry(e.link).or_default();
            let same = group.iter().copied().find(|i| e.link != 0 && !events[*i].0.contains(&ch) && events[*i].1 == e);
            match same {
                Some(i) => {
                    events[i].0.insert(ch);
                }
                None => {
                    apart += (e.link != 0 && !group.is_empty()) as usize;
                    group.push(events.len());
                    events.push((BTreeSet::from([ch]), e));
                }
            }
        }
        if apart > 0 {
            self.notes.add_many(Outcome::Dropped, "links between picture and sound that are separate events", apart, &self.s.name);
        }
        events
    }
    fn markers(&mut self) -> Vec<(i64, LabelColor, String)> {
        let s = self.s;
        let mut out: Vec<(i64, LabelColor, String)> =
            s.markers.iter().map(|m| (s.rate.to_frame_round(m.t), m.color, m.name.clone())).collect();
        for t in s.tracks() {
            for c in &t.clips {
                for m in &c.markers {
                    self.notes.approximated("clip markers: they become timeline markers", place(s, t, c));
                    out.push((s.rate.to_frame_round(c.start + m.t - c.key_origin), m.color, m.name.clone()));
                }
            }
        }
        out.sort_by_key(|m| m.0);
        out
    }
}
fn one_line(s: &str) -> String {
    s.replace(['\n', '\r', '\t'], " ")
}
/// Signed constant speed, the average one of a ramp.
fn speed_of(c: &Clip) -> f64 {
    if c.remap.len() > 1 && !c.freeze {
        let d = (c.source_time(c.end()) - c.source_time(c.start)).0 as f64 / c.dur.0.max(1) as f64;
        return if d == 0.0 { 1.0 } else { d };
    }
    if c.reverse { -c.speed } else { c.speed }
}
/// Channels of an event (0 = picture, 1… = sound) as the field of the event line and the line for channels 3 and 4.
fn channel_field(ch: &BTreeSet<usize>) -> (&'static str, Option<String>) {
    let has = |c: usize| ch.contains(&c);
    let field = match (has(0), has(1), has(2)) {
        (true, true, true) => "AA/V",
        (true, true, false) => "B",
        (true, false, true) => "A2/V",
        (true, false, false) => "V",
        (false, true, true) => "AA",
        (false, true, false) => "A",
        (false, false, true) => "A2",
        (false, false, false) => "NONE",
    };
    let aud = match (has(3), has(4)) {
        (true, true) => Some("AUD   3    4".into()),
        (true, false) => Some("AUD   3".into()),
        (false, true) => Some("AUD        4".into()),
        _ => None,
    };
    (field, aud)
}
