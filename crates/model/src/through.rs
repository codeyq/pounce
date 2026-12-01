//! What a cut leaves of a clip: fades that go on in the next part, transitions that reach over it, and which clips are parts of one.
use crate::edit::content_goes_on;
use crate::model::*;
use crate::validate::MAX_T;
use pn_base::*;

/// The right one of two clips goes on with the source of the left one, seen or heard like it: a transition of the one reaches over the other.
pub fn one_source(l: &Clip, r: &Clip) -> bool {
    l.end() == r.start && r.head.is_none() && l.enabled == r.enabled && content_goes_on(l, r)
}
/// Further parts than this are not looked at.
pub const PARTS: usize = 256;
/// The first of the clips that the clip at `i` goes on with.
pub fn first_part(t: &Track, i: usize) -> usize {
    let mut k = i;
    while k > 0 && i - k < PARTS && one_source(&t.clips[k - 1], &t.clips[k]) {
        k -= 1
    }
    k
}
/// The last of the clips that go on with the clip at `i`.
pub fn last_part(t: &Track, i: usize) -> usize {
    let mut k = i;
    while k + 1 < t.clips.len() && k - i < PARTS && one_source(&t.clips[k], &t.clips[k + 1]) {
        k += 1
    }
    k
}
/// Both sides of a cut show the same fades on: none lies on it, or the one that does goes on.
pub fn fades_go_on(l: &Clip, r: &Clip) -> bool {
    let (a, b) = (l.fade_in_part, r.fade_in_part);
    let rising = if r.fade_in.0 <= 0 {
        a.after.0 == 0
    } else {
        l.fade_in == l.dur && b.before == a.before + l.dur && a.after == r.fade_in + b.after
    };
    let (a, b) = (l.fade_out_part, r.fade_out_part);
    let falling = if l.fade_out.0 <= 0 {
        b.before.0 == 0
    } else {
        r.fade_out == r.dur && b.before == a.before + l.fade_out && a.after == r.fade_out + b.after
    };
    rising && falling
}
impl Clip {
    /// The fades of what is left of it in front of `t`.
    pub(crate) fn fades_before(&self, t: Time) -> [(Time, Beyond); 2] {
        let (i, o) = (self.fade_in_part, self.fade_out_part);
        let rise = self.fade_in.min(t - self.start);
        let fall = (t - (self.end() - self.fade_out)).clamp(Time::ZERO, self.fade_out);
        [
            (rise, if rise.0 > 0 { Beyond { before: i.before, after: i.after + self.fade_in - rise } } else { Beyond::default() }),
            (fall, if fall.0 > 0 { Beyond { before: o.before, after: o.after + self.fade_out - fall } } else { Beyond::default() }),
        ]
    }
    /// The fades of what is left of it from `t` on.
    pub(crate) fn fades_behind(&self, t: Time) -> [(Time, Beyond); 2] {
        let (i, o) = (self.fade_in_part, self.fade_out_part);
        let rise = (self.start + self.fade_in - t).clamp(Time::ZERO, self.fade_in);
        let fall = self.fade_out.min(self.end() - t);
        [
            (rise, if rise.0 > 0 { Beyond { before: i.before + self.fade_in - rise, after: i.after } } else { Beyond::default() }),
            (fall, if fall.0 > 0 { Beyond { before: o.before + self.fade_out - fall, after: o.after } } else { Beyond::default() }),
        ]
    }
    pub(crate) fn set_fades(&mut self, [i, o]: [(Time, Beyond); 2]) {
        (self.fade_in, self.fade_in_part, self.fade_out, self.fade_out_part) = (i.0, i.1, o.0, o.1)
    }
    /// Nothing about its fades has to be put right (the most of clips, at every edit).
    pub(crate) fn fades_fit(&self) -> bool {
        let whole = [self.fade_in_part, self.fade_out_part, self.life] == [Beyond::default(); 3];
        whole && self.fade_in.0 >= 0 && self.fade_out.0 >= 0 && self.fade_in <= self.dur && self.fade_out <= self.dur - self.fade_in
            || !whole && self.fades_alone().fit_fades()
    }
    /// A clip with nothing but its length and its fades.
    pub(crate) fn fades_alone(&self) -> Clip {
        Clip {
            start: self.start,
            dur: self.dur,
            fade_in: self.fade_in,
            fade_out: self.fade_out,
            fade_in_part: self.fade_in_part,
            fade_out_part: self.fade_out_part,
            life: self.life,
            ..Default::default()
        }
    }
    /// Fades that fit into it: whole ones become shorter, of one that a cut fell into as much is shown as there is room for. True: nothing changed.
    pub(crate) fn fit_fades(&mut self) -> bool {
        let was = (self.fade_in, self.fade_in_part, self.fade_out, self.fade_out_part, self.life);
        let whole = |x: Beyond| x == Beyond::default();
        for x in [&mut self.fade_in_part, &mut self.fade_out_part, &mut self.life] {
            (x.before, x.after) = (x.before.clamp(Time::ZERO, MAX_T), x.after.clamp(Time::ZERO, MAX_T))
        }
        let dur = self.dur.max(Time::ZERO);
        // what lies behind the beginning of a fade-in is shown as far as the clip goes
        self.fade_in = self.fade_in.max(Time::ZERO);
        if !whole(self.fade_in_part) {
            let rest = self.fade_in + self.fade_in_part.after;
            self.fade_in = rest.min((dur - self.fade_out.max(Time::ZERO)).max(Time::ZERO));
            self.fade_in_part.after = rest - self.fade_in;
        }
        self.fade_in = self.fade_in.min(dur);
        // and what lies in front of the end of a fade-out
        self.fade_out = self.fade_out.max(Time::ZERO);
        if !whole(self.fade_out_part) {
            let rest = self.fade_out + self.fade_out_part.before;
            self.fade_out = rest.min(dur - self.fade_in);
            self.fade_out_part.before = rest - self.fade_out;
        }
        self.fade_out = self.fade_out.min(dur - self.fade_in);
        if self.fade_in.0 == 0 {
            self.fade_in_part = Beyond::default()
        }
        if self.fade_out.0 == 0 {
            self.fade_out_part = Beyond::default()
        }
        was == (self.fade_in, self.fade_in_part, self.fade_out, self.fade_out_part, self.life)
    }
}
