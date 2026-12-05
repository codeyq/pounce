//! How the progress of a transition runs, and what stands in for media that does not exist. One place for renderer, interface and commands.
use crate::edit::{handle_head, handle_tail};
use crate::model::*;
use crate::params::bezier_ease;
use crate::schemas;
use crate::shown::Shown;
use pn_base::*;

/// The course of a transition.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Ease {
    /// What belongs to the kind: dissolves and wipes run evenly, moves start and stop softly.
    Auto,
    Linear,
    Smooth,
    SCurve,
    In,
    Out,
    /// Handles of a Bézier curve from (0,0) to (1,1).
    Custom([f32; 4]),
}
impl Ease {
    pub fn of(t: &Transition) -> Ease {
        let Some(s) = schemas::transition(&t.kind) else { return Ease::Auto };
        let word = |id: &str| s.find(id).map_or([0.0; 4], |i| t.params.get(s, i, Time::ZERO));
        match word("ease")[0] as usize {
            1 => Ease::Linear,
            2 => Ease::Smooth,
            3 => Ease::SCurve,
            4 => Ease::In,
            5 => Ease::Out,
            6 => {
                let (a, b) = (word("ease_from"), word("ease_to"));
                Ease::Custom([a[0], a[1], b[0], b[1]])
            }
            _ => Ease::Auto,
        }
    }
    /// 0 at 0, 1 at 1, never outside and never backwards between ordered handles.
    pub fn at(self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Ease::Auto | Ease::Linear => x,
            Ease::Smooth => x * x * (3.0 - 2.0 * x),
            Ease::SCurve => x * x * x * (x * (x * 6.0 - 15.0) + 10.0),
            Ease::In => x * x,
            Ease::Out => x * (2.0 - x),
            Ease::Custom([a, b, c, d]) => bezier_ease(a, b, c, d, x).clamp(0.0, 1.0),
        }
    }
    /// The same with the kind's own course in the place of `Auto`.
    pub fn or(self, own: Ease) -> Ease {
        if self == Ease::Auto { own } else { self }
    }
    /// Bézier handles that come closest, for an editor that starts from a preset.
    pub fn handles(self) -> [f32; 4] {
        match self {
            Ease::Auto | Ease::Linear => [1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0],
            Ease::Smooth => [1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0],
            Ease::SCurve => [0.5, 0.0, 0.5, 1.0],
            Ease::In => [1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0 / 3.0],
            Ease::Out => [1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 1.0],
            Ease::Custom(v) => v,
        }
    }
}
/// The course a kind has of its own.
pub fn own_ease(kind: &str) -> Ease {
    match kind {
        "dip_to_color" | "page_turn" => Ease::Smooth,
        "push" | "slide" | "cover" | "split" | "zoom_blur" | "spin" | "whip_pan" | "cube" | "flip" => Ease::SCurve,
        _ => Ease::Linear,
    }
}

/// What a transition can be set to: of one that is a composition, what that publishes.
pub fn schema(p: &Project, t: &Transition) -> Option<&'static crate::params::ParamSchema> {
    match t.comp {
        0 => schemas::transition(&t.kind),
        c => p.comp(c).map(|g| g.published_schema()),
    }
}
/// The type of a transition that is a composition.
pub const COMP: &str = "comp";
/// The media item whose brightness drives a transition ("media:7" in its parameters). An item and not a file: it is found again, archived and counted
/// as used like every other.
pub fn picture(t: &Transition) -> Option<Id> {
    schemas::transition(&t.kind)?.find("media")?;
    let s = t.params.text("media").trim();
    s.strip_prefix("media:").unwrap_or(s).parse().ok().filter(|i| *i != 0)
}
pub fn set_picture(t: &mut Transition, id: Option<Id>) {
    match id {
        Some(i) => t.params.set_text("media", &format!("media:{i}")),
        None => t.params.reset("media"),
    }
}
/// Pictures that a clip needs besides its own: of its transitions, of its effects, and the mattes of its grades.
pub fn pictures(c: &Clip) -> impl Iterator<Item = Id> + '_ {
    c.head.iter().chain(&c.tail).filter_map(picture).chain(c.fx.iter().filter_map(crate::mattes::second)).chain(crate::mattes::of_clip(c))
}
/// Every one of them gets another id; None takes it away.
pub fn map_pictures(c: &mut Clip, to: &mut dyn FnMut(Id) -> Option<Id>) {
    c.grade.iter_mut().chain(&mut c.versions).for_each(|g| crate::mattes::map(g, to));
    map_driven(c, to)
}
/// Those of its transitions and effects alone.
pub fn map_driven(c: &mut Clip, to: &mut dyn FnMut(Id) -> Option<Id>) {
    for t in c.head.iter_mut().chain(&mut c.tail) {
        if let Some(i) = picture(t) {
            let n = to(i);
            if n != Some(i) {
                set_picture(t, n)
            }
        }
    }
    for f in &mut c.fx {
        if let Some(i) = crate::mattes::second(f) {
            let n = to(i);
            if n != Some(i) {
                crate::mattes::set_second(f, n)
            }
        }
    }
}
/// What is shown where the media of a clip ends inside a transition.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Missing {
    /// The last (first) frame stands still.
    #[default]
    Freeze,
    /// The frames before the end once more, backwards.
    Bounce,
    /// The frames before the end once more.
    Repeat,
}
impl Missing {
    pub fn of(t: &Transition) -> Missing {
        let v = schemas::transition(&t.kind).and_then(|s| s.find("missing").map(|i| t.params.get(s, i, Time::ZERO)[0])).unwrap_or(0.0);
        [Missing::Freeze, Missing::Bounce, Missing::Repeat].get(v as usize).copied().unwrap_or_default()
    }
}
/// The part of a transition's side that has no media: timeline time [from, to) and where it is.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Hole {
    pub from: Time,
    pub to: Time,
    /// Frame on which media is there again, or was there last.
    edge: Time,
    frame: Time,
    /// Media is missing after the clip (outgoing side).
    after: bool,
    /// Where the clip itself begins or ends: nothing outside of it and its handles is shown.
    limit: Time,
}
impl Hole {
    /// What the transition over [from, to) lacks of the clip that leaves.
    pub fn outgoing(p: &Project, s: &Sequence, c: &Clip, to: Time) -> Option<Hole> {
        let room = handle_tail(p, c);
        let end = frame_from(s.rate, c.end() + room.min(Time::SECOND * 86_400));
        (room < Time::MAX && end < to).then(|| Hole {
            from: end,
            to,
            edge: end - s.rate.frame_dur(),
            frame: s.rate.frame_dur(),
            after: true,
            limit: c.start,
        })
    }
    /// What it lacks of the clip that comes.
    pub fn incoming(p: &Project, s: &Sequence, c: &Clip, from: Time) -> Option<Hole> {
        let room = handle_head(p, c);
        let start = frame_from(s.rate, c.start - room.min(Time::SECOND * 86_400));
        (room < Time::MAX && start > from).then(|| Hole {
            from,
            to: start,
            edge: start,
            frame: s.rate.frame_dur(),
            after: false,
            limit: c.end() - s.rate.frame_dur(),
        })
    }
    /// The clip is a part of one that a cut divided: that begins at `start`, its last frame is at `last`.
    pub fn within(mut self, start: Time, last: Time) -> Hole {
        self.limit = if self.after { start } else { last };
        self
    }
    /// What the clip shows at `t`: from beside the hole, where there is nothing to show.
    pub fn shown(&self, p: &Project, c: &Clip, kind: TrackKind, t: Time, how: Missing) -> Shown {
        let x = self.instead(t, how);
        let s = p.shown(c, kind, x);
        if x != t && how == Missing::Bounce { Shown { speed: -s.speed, ..s } } else { s }
    }
    /// The moment of the clip that is shown instead of `t`.
    pub fn instead(&self, t: Time, how: Missing) -> Time {
        if t < self.from || t >= self.to {
            return t;
        }
        let x = match (how, self.after) {
            (Missing::Freeze, _) => return t,
            (Missing::Bounce, _) => self.edge + self.edge - t,
            (Missing::Repeat, true) => t - (self.to - self.from),
            (Missing::Repeat, false) => t + (self.to - self.from),
        };
        if self.after { x.max(self.limit) } else { x.min(self.limit) }
    }
}
/// The frame at or after a time.
pub fn frame_from(r: FrameRate, t: Time) -> Time {
    let d = r.snap_down(t);
    if d < t { r.from_frame(r.to_frame(t) + 1) } else { d }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn courses_begin_and_end_exactly_and_never_run_back() {
        for e in [
            Ease::Auto,
            Ease::Linear,
            Ease::Smooth,
            Ease::SCurve,
            Ease::In,
            Ease::Out,
            Ease::Custom([0.9, 0.0, 0.1, 1.0]),
            Ease::Custom([0.2, 0.9, 0.3, 1.0]),
        ] {
            assert_eq!((e.at(0.0), e.at(1.0)), (0.0, 1.0), "{e:?}");
            let v: Vec<f32> = (0..=200).map(|i| e.at(i as f32 / 200.0)).collect();
            assert!(v.windows(2).all(|w| w[1] >= w[0] - 1e-6), "{e:?}");
            // what an editor starts from is the same course
            if !matches!(e, Ease::SCurve) {
                let [a, b, c, d] = e.handles();
                assert!((0..=20).all(|i| (Ease::Custom([a, b, c, d]).at(i as f32 / 20.0) - e.at(i as f32 / 20.0)).abs() < 2e-3), "{e:?}");
            }
        }
        for e in [Ease::Smooth, Ease::SCurve, Ease::Linear] {
            assert!((e.at(0.5) - 0.5).abs() < 1e-6 && (e.at(0.2) + e.at(0.8) - 1.0).abs() < 1e-5);
        }
    }
    #[test]
    fn holes_are_filled_from_the_frames_beside_them() {
        let fd = Time(FLICKS / 25);
        let f = |n: i64| fd * n;
        // media ends with frame 99, the transition goes on to frame 109
        let h = Hole { from: f(100), to: f(110), edge: f(99), frame: fd, after: true, limit: f(0) };
        let shown = |m| (98..111).map(|n| h.instead(f(n), m).0 / fd.0).collect::<Vec<_>>();
        assert_eq!(shown(Missing::Freeze), (98..111).collect::<Vec<_>>());
        assert_eq!(shown(Missing::Bounce), [98, 99, 98, 97, 96, 95, 94, 93, 92, 91, 90, 89, 110]);
        assert_eq!(shown(Missing::Repeat), [98, 99, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 110]);
        // media begins with frame 100, the transition with frame 94
        let h = Hole { from: f(94), to: f(100), edge: f(100), frame: fd, after: false, limit: f(200) };
        let shown = |m| (93..102).map(|n| h.instead(f(n), m).0 / fd.0).collect::<Vec<_>>();
        assert_eq!(shown(Missing::Bounce), [93, 106, 105, 104, 103, 102, 101, 100, 101]);
        assert_eq!(shown(Missing::Repeat), [93, 100, 101, 102, 103, 104, 105, 100, 101]);
        // a clip shorter than the hole is not left
        let h = Hole { from: f(100), to: f(110), edge: f(99), frame: fd, after: true, limit: f(95) };
        assert!((100..110).all(|n| h.instead(f(n), Missing::Bounce) >= f(95)));
    }
}
