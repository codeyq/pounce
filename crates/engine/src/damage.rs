//! What is wrong with media, as data: for renders (what was delivered in place of the truth), and for clips on the timeline.
use crate::frames::FrameFault;
use pn_base::*;
use pn_media::Fault;
use pn_model::*;
use serde::{Deserialize, Serialize};

/// What a render does about data that cannot be decoded. What cannot be read always ends it.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Damaged {
    /// The render fails and says where.
    #[default]
    Fail,
    /// The neighbouring picture (silence) stands in, and every place is listed.
    Conceal,
}
/// A place of a render where something stands in for damaged media.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Concealed {
    pub clip: Id,
    pub media: Id,
    /// Of the media.
    pub name: String,
    /// Timeline frames [from, to).
    pub from: i64,
    pub to: i64,
    /// Timeline timecode of the first and of the last frame.
    pub tc: String,
    pub tc_end: String,
    /// First frame of the source (for sound: of the timeline's rate).
    pub source: i64,
    pub fault: Fault,
    pub sound: bool,
}
/// Collects places in the order of the timeline.
#[derive(Default)]
pub(crate) struct Ledger {
    list: Vec<Concealed>,
}
impl Ledger {
    /// A picture; `step`: timeline frames between two pictures of the render.
    pub fn picture(&mut self, p: &Project, frame: i64, step: i64, f: &FrameFault) {
        let at = self
            .list
            .iter_mut()
            .rev()
            .find(|c| c.clip == f.clip && c.media == f.media && !c.sound && c.to + step > frame && c.from <= frame);
        if let Some(c) = at {
            c.to = c.to.max(frame + 1);
            return;
        }
        let name = p.media.get(&f.media).map_or_else(|| file_name(&f.path).to_string(), |m| m.name.clone());
        self.list.push(Concealed {
            clip: f.clip,
            media: f.media,
            name,
            from: frame,
            to: frame + 1,
            source: f.frame,
            fault: f.fault,
            ..Default::default()
        });
    }
    pub fn sound(&mut self, p: &Project, s: &Sequence, v: &[pn_audio::offline::DamagedSound]) {
        for d in v {
            let name = p.media.get(&d.media).map_or("?".into(), |m| m.name.clone());
            let (from, to) = (s.rate.to_frame(d.from), s.rate.to_frame(d.to - Time(1)) + 1);
            let c = Concealed {
                clip: d.clip,
                media: d.media,
                name,
                from,
                to: to.max(from + 1),
                source: s.rate.to_frame(d.source),
                fault: Fault::Damaged,
                sound: true,
                ..Default::default()
            };
            if !self.list.iter().any(|x| (x.clip, x.from, x.to, x.sound) == (c.clip, c.from, c.to, true)) {
                self.list.push(c)
            }
        }
    }
    pub fn take(&mut self, s: &Sequence) -> Vec<Concealed> {
        let mut v = std::mem::take(&mut self.list);
        let tc = |f: i64| s.rate.timecode(s.rate.to_frame_round(s.rate.from_frame(f) + s.start_tc), s.drop_frame);
        for c in &mut v {
            (c.tc, c.tc_end) = (tc(c.from), tc(c.to - 1));
        }
        v.sort_by_key(|c| (c.from, c.sound, c.clip));
        v
    }
}
impl Concealed {
    pub fn text(&self) -> String {
        let what = if self.sound { "the sound is silent" } else { "another picture stands in" };
        let n = self.to - self.from;
        let span = if n == 1 { self.tc.clone() } else { format!("{} to {} ({n} frames)", self.tc, self.tc_end) };
        format!("{span}: {} is damaged, {what}", self.name)
    }
}
/// Whether a file is the report of an earlier render, and not somebody's.
pub(crate) fn is_report(f: &std::path::Path) -> bool {
    pn_base::bounded::head(f, HEADER.len()).is_ok_and(|d| d == HEADER.as_bytes())
}
/// How such a table begins.
const HEADER: &str = "Places of this render where damaged media was replaced.";
/// The table that lies beside a render with damage.
pub(crate) fn report(path: &str, project: &str, timeline: &str, list: &[Concealed]) -> String {
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let mut o = format!(
        "{HEADER} Timecodes are those of the timeline, first and last frame.\nFile\t{}\nProject\t{}\nTimeline\t{}\n\nFrom\tTo\tFrames\tClip\tMedia\tSource frame\tWhat\n",
        clean(path),
        clean(project),
        clean(timeline)
    );
    for c in list {
        let what = if c.sound { "sound damaged, silent" } else { "picture damaged, another one stands in" };
        o += &format!("{}\t{}\t{}\tclip:{}\t{}\t{}\t{what}\n", c.tc, c.tc_end, c.to - c.from, c.clip, clean(&c.name), c.source);
    }
    o
}

// ------------------------------------------------------------------ clips on the timeline
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipState {
    /// The file is missing.
    Offline,
    /// It is there but could not be read the last time it was tried.
    Unreadable,
    /// Parts of it cannot be decoded.
    Damaged,
    /// It reaches behind the end of its media.
    Behind,
}
/// What is known about the media of a clip, for drawing it; None = nothing is wrong as far as is known.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClipHealth {
    pub state: ClipState,
    /// Parts of the clip that are damaged, in timeline time; empty = all of it.
    pub ranges: Vec<(Time, Time)>,
    pub text: String,
    /// How far it reaches behind the end of its media.
    #[serde(skip_serializing_if = "is_zero")]
    pub by: Time,
}
fn is_zero(t: &Time) -> bool {
    *t == Time::ZERO
}
/// Files that the enabled clips of a timeline use, also inside compounds.
pub fn files_of(p: &Project, s: &Sequence) -> Vec<String> {
    let (mut out, mut done, mut todo) = (vec![], vec![s.id], vec![s]);
    while let Some(s) = todo.pop() {
        for c in s.tracks().flat_map(|t| &t.clips).filter(|c| c.enabled) {
            if let Some(m) = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media) {
                out.push(m.path.clone());
                out.push(m.proxy_path.clone());
            } else if let Some(n) = p.seq(c.sequence).filter(|n| !done.contains(&n.id)) {
                done.push(n.id);
                todo.push(n);
            }
        }
    }
    out.retain(|f| !f.is_empty());
    out.sort();
    out.dedup();
    out
}
impl crate::Engine {
    /// Changes whenever `clip_health` may give something else (beside edits of the project).
    pub fn health_rev(&self) -> u64 {
        self.frames.health_rev()
    }
    /// From what was decoded so far; opens nothing. `video`: the clip lies on a video track.
    pub fn clip_health(&self, p: &Project, c: &Clip, video: bool) -> Option<ClipHealth> {
        let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media)?;
        let whole = |state, text: String| Some(ClipHealth { state, ranges: vec![], text, by: Time::ZERO });
        if m.offline {
            return whole(ClipState::Offline, format!("{} is missing", m.path));
        }
        let parts: Vec<(Time, Time)> = if video {
            let k = self.frames.known(&m.path, m.pictures(), c.stream).unwrap_or_default();
            if let Some(e) = k.unreadable {
                return whole(ClipState::Unreadable, e);
            }
            k.damage
        } else {
            let a = self.sound.assets.opened(m, c.stream);
            a.map_or(vec![], |a| {
                let rate = a.sample_rate() as i64;
                a.damage().iter().map(|d| (Time::from_scale(d.from, rate), Time::from_scale(d.to, rate))).collect()
            })
        };
        let (from, until) = c.source_range();
        let until = from.max(until);
        if let Some(b) = crate::reached::reaches(m, c, !video, until, Time::ZERO) {
            let Some(end) = b.end else { return whole(ClipState::Unreadable, format!("{} has no {}", m.name, if video { "picture" } else { "sound" })) };
            let text = format!("{:.2} s behind the end of {} at {}", b.by().secs(), m.name, end.clock());
            let r = if c.freeze { Some((c.start, c.end())) } else { pn_audio::offline::on_timeline(c, end, until) };
            return Some(ClipHealth { state: ClipState::Behind, ranges: r.into_iter().collect(), text, by: b.by() });
        }
        let ranges: Vec<(Time, Time)> = parts.iter().filter_map(|(a, b)| pn_audio::offline::on_timeline(c, *a, *b)).collect();
        if ranges.is_empty() {
            return None;
        }
        let what = if video { "pictures" } else { "sound" };
        Some(ClipHealth { state: ClipState::Damaged, text: format!("{what} of {} damaged in {} places", m.name, ranges.len()), ranges, by: Time::ZERO })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places_are_merged_and_reported() {
        let s = Sequence { rate: FrameRate::new(25, 1), start_tc: Time::from_secs(3600.), ..Default::default() };
        let mut p = Project::default();
        let m = MediaItem { id: 7, name: "a\tb.mp4".into(), ..Default::default() };
        p.media.insert(7, std::sync::Arc::new(m));
        let f = |clip, frame| FrameFault {
            media: 7,
            clip,
            path: "/x/a.mp4".into(),
            pictures: Pictures::Auto,
            frame,
            fault: Fault::Damaged,
            text: String::new(),
            shown: true,
        };
        let mut l = Ledger::default();
        for k in [10, 11, 12, 20, 21] {
            l.picture(&p, k, 1, &f(1, 100 + k));
        }
        l.picture(&p, 11, 1, &f(2, 5));
        // every second frame of a slower render
        for k in [40, 42, 44] {
            l.picture(&p, k, 2, &f(1, k));
        }
        let v = l.take(&s);
        assert_eq!(
            v.iter().map(|c| (c.clip, c.from, c.to, c.source)).collect::<Vec<_>>(),
            [(1, 10, 13, 110), (2, 11, 12, 5), (1, 20, 22, 120), (1, 40, 45, 40)]
        );
        assert_eq!((v[0].tc.as_str(), v[0].tc_end.as_str()), ("01:00:00:10", "01:00:00:12"));
        let r = report("/out/x.mov", "P", "T", &v);
        assert_eq!(r.lines().count(), 6 + 4);
        assert!(r.lines().skip(6).all(|l| l.split('\t').count() == 7), "{r}");
        assert!(l.take(&s).is_empty());
        let j = serde_json::to_value(&v[0]).unwrap();
        assert_eq!((j["fault"].as_str(), j["sound"].as_bool()), (Some("damaged"), Some(false)));
        assert_eq!(serde_json::from_value::<Concealed>(j).unwrap(), v[0]);
    }
}
