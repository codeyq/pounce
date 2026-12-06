//! The range of a job of the render queue. It is the one that the job had when it was added or last changed, and stands in the job: marks that are set or
//! cleared later, other jobs and edits of the timeline change nothing of it. Only the draft, which is what would be added now, looks at the marks.
use crate::model::*;
use crate::schemas_job::RANGES;
use pn_base::*;

/// Where one end of a range comes from.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Of {
    /// Somebody said it just now.
    Given,
    /// It stands in the job already.
    Kept,
    Mark,
    /// There is no mark, or marks do not count: an end of the timeline.
    Whole,
}
fn says_all(j: &RenderJob) -> bool {
    let s = crate::schemas::job();
    s.find("range").is_some_and(|i| RANGES.get(j.params.i(s, i, Time::ZERO).max(0) as usize) == Some(&"all"))
}
fn say(j: &mut RenderJob, all: bool) {
    if says_all(j) == all {
        return;
    }
    let s = crate::schemas::job();
    if let Some(i) = RANGES.iter().position(|r| *r == if all { "all" } else { "in_out" }) {
        let _ = j.params.set_f(s, "range", i as f32);
    }
}
/// Both ends stand in the job. (A job of photos has none: it is of photos, not of a time.)
pub fn stored(j: &RenderJob) -> bool {
    j.mark_in.is_some() && j.mark_out.is_some() || j.photos.is_some()
}
/// It was the whole of its timeline when it got its range.
pub fn whole(j: &RenderJob) -> bool {
    stored(j) && says_all(j)
}
/// The range of a job, in the time of its timeline: what stands in it, and where nothing does what the marks say now.
pub fn span(j: &RenderJob, s: &Sequence) -> ((Time, Of), (Time, Of)) {
    let all = says_all(j);
    let end = |own: Option<Time>, mark: Option<Time>, whole: Time| match (own, mark.filter(|_| !all)) {
        (Some(t), _) => (t, Of::Kept),
        (None, Some(t)) => (t, Of::Mark),
        (None, None) => (whole, Of::Whole),
    };
    (end(j.mark_in, s.mark_in, Time::ZERO), end(j.mark_out, s.mark_out, s.duration()))
}
/// The job takes the range that it has now for good.
pub fn take(j: &mut RenderJob, s: &Sequence) -> (Of, Of) {
    let ((a, x), (b, y)) = span(j, s);
    (j.mark_in, j.mark_out) = (Some(a), Some(b));
    say(j, (x, y) == (Of::Whole, Of::Whole));
    (x, y)
}
/// Nothing stands in the job any more: the next `take` looks at the timeline anew.
pub fn anew(j: &mut RenderJob) {
    (j.mark_in, j.mark_out) = (None, None)
}
fn timeline(p: &Project, j: &RenderJob) -> Option<SequenceRef> {
    if j.sequence == 0 { p.active().cloned() } else { p.seq(j.sequence).cloned() }
}
fn settle_one(p: &Project, j: &mut RenderJob) -> bool {
    let Some(s) = timeline(p, j).filter(|s| s.frame_count() > 0) else { return false };
    j.sequence = s.id;
    take(j, &s);
    true
}
/// After an edit: a job that is new, or of which somebody said that it is looked at anew, has a range.
pub fn settle(p: &mut Project) {
    if p.queue.iter().all(stored) {
        return;
    }
    let mut queue = std::mem::take(&mut p.queue);
    for j in queue.iter_mut().filter(|j| !stored(j)) {
        settle_one(p, j);
    }
    p.queue = queue
}
/// Jobs of earlier versions looked at the marks when they began. They have the range now that they have when the file is opened; what is said of it.
pub(crate) fn opened(p: &mut Project) -> Option<String> {
    let mut queue = std::mem::take(&mut p.queue);
    let ids: Vec<String> = queue.iter_mut().filter(|j| !stored(j)).filter_map(|j| settle_one(p, j).then(|| format!("job:{}", j.id))).collect();
    p.queue = queue;
    if ids.is_empty() {
        return None;
    }
    let more = if ids.len() > 8 { format!(" and {} more", ids.len() - 8) } else { String::new() };
    Some(format!("{} job(s) of the render queue had no range of their own and followed the marks, now each has the one that the marks give: {}", ids.len(), ids[..ids.len().min(8)].join(", ") + &more))
}
