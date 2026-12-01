//! What an edit does out of sight: how many clips on how many tracks move with it, and which tracks stay (G-84, G-97).
use super::geom::Geom;
use super::prelude::*;

#[derive(Default, Debug, PartialEq)]
pub struct Moves {
    pub clips: usize,
    pub tracks: usize,
    /// Of those, outside the view.
    pub hidden: usize,
    /// Clips that lost a part of themselves or went away, and their tracks.
    pub cut: usize,
    pub cut_tracks: usize,
    /// Tracks that have items behind the edit point and did not follow.
    pub stayed: Vec<String>,
}
/// `own`: what was edited itself. Which tracks stayed is in the result of the command (`stayed`).
pub fn moves(base: &Sequence, now: &Sequence, own: &dyn Fn(Id) -> bool, view: Option<&Geom>) -> Moves {
    let mut m = Moves::default();
    let seen = view.map(|g| g.ax.visible());
    for t in now.tracks() {
        let Some(b) = base.track(t.id) else { continue };
        let (mut n, mut cut) = (0, 0);
        if !Arc::ptr_eq(b, t) {
            let new: HashMap<Id, &ClipRef> = t.clips.iter().map(|c| (c.id, c)).collect();
            for o in b.clips.iter().filter(|c| !own(c.id)) {
                let Some(c) = new.get(&o.id) else {
                    cut += 1;
                    continue;
                };
                let split = |c: &Clip| t.clips.iter().any(|x| x.media == o.media && x.sequence == o.sequence && x.dur + c.dur == o.dur && x.src_in != o.src_in && b.index_of(x.id).is_none());
                if c.dur != o.dur && c.start == o.start && split(c) {
                    // made room in the middle of it: both parts are there
                    n += 1;
                } else if c.dur != o.dur {
                    cut += 1;
                } else if c.start != o.start {
                    n += 1;
                    let out = seen.is_some_and(|(a, e)| c.end() < a || c.start > e) || view.is_some_and(|g| g.lane_of(t.id).is_none());
                    m.hidden += out as usize;
                }
            }
        }
        m.cut += cut;
        m.cut_tracks += (cut > 0) as usize;
        m.clips += n;
        m.tracks += (n > 0) as usize;
    }
    m
}
impl Moves {
    /// The tracks that the command says did not follow (also of the steps of a batch).
    pub fn stayed(mut self, out: &serde_json::Value) -> Moves {
        let one = |v: &serde_json::Value, m: &mut Moves| {
            for t in v["ripple"]["stayed"].as_array().into_iter().flatten().filter_map(|t| t.as_str()) {
                if !m.stayed.iter().any(|x| x == t) {
                    m.stayed.push(t.to_string());
                }
            }
        };
        one(out, &mut self);
        for r in out["results"].as_array().into_iter().flatten() {
            one(r, &mut self);
        }
        self
    }
    /// "moves 5 clips · 3 tracks · A2 did not follow".
    pub fn text(&self) -> String {
        let mut v = vec![];
        if self.clips > 0 {
            v.push(trf("tl.moves", &[("n", &count("clip", self.clips)), ("t", &count("track", self.tracks))]));
        }
        if self.hidden > 0 && self.hidden < self.clips {
            v.push(trf("tl.out_of_view", &[("n", &self.hidden.to_string())]));
        }
        let c = covers(self.cut, self.cut_tracks);
        if !c.is_empty() {
            v.push(c);
        }
        if !self.stayed.is_empty() {
            v.push(trf("tl.stayed", &[("t", &self.stayed.join(pick(", ", "、")))]));
        }
        v.join(" · ")
    }
}
/// "covers 6 clips · 2 tracks", empty when nothing is covered.
pub fn covers(clips: usize, tracks: usize) -> String {
    if clips == 0 {
        return String::new();
    }
    trf("tl.covers", &[("n", &count("clip", clips)), ("t", &count("track", tracks))])
}
/// "1 clip", "3 tracks".
pub fn count(what: &str, n: usize) -> String {
    let k = match (what, n) {
        ("clip", 1) => "tl.one_clip",
        ("clip", _) => "tl.n_clips",
        (_, 1) => "tl.one_track",
        _ => "tl.n_tracks",
    };
    trf(k, &[("n", &n.to_string())])
}
