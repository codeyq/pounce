//! Jobs that wait in the queue and were given another size, rate or colour by an edit of their timeline or of the project (N4 of V-6, round 14): a job
//! without values of its own follows, and nobody else says so.
use crate::*;
use pn_engine::export::{ExportSettings, Kind};

/// What a job will be, as far as it can follow something.
#[derive(PartialEq)]
struct Will {
    size: Option<(u32, u32)>,
    rate: Option<String>,
    space: Option<String>,
    peak: Option<i64>,
}
fn will(p: &Project, j: &RenderJob) -> Option<Will> {
    let s = pn_engine::job::sequence(p, j)?;
    let set = ExportSettings::from_params(&j.params).ok()?;
    let (pictures, moving) = (set.kind != Kind::AudioOnly, matches!(set.kind, Kind::Movie | Kind::ImageSequence));
    let hdr = matches!(pn_color::space(&set.space(p, s)).tf, pn_color::Transfer::Pq | pn_color::Transfer::Hlg);
    Some(Will {
        size: pictures.then(|| set.frame_size(s)),
        rate: moving.then(|| set.rate.unwrap_or(s.rate).to_string()),
        space: pictures.then(|| set.space(p, s)),
        peak: (pictures && hdr).then(|| set.peak(p, s).round() as i64),
    })
}
/// (the job, what is otherwise now and how it is kept).
pub(crate) struct Follows(Vec<(Id, String)>);
/// Jobs of both that were not changed themselves. Their state is looked at when nothing is locked: `told`.
pub(crate) fn of(before: &Project, after: &Project) -> Follows {
    let mut out = vec![];
    if pn_model::actor() == "person" {
        return Follows(out);
    }
    for j in &after.queue {
        let Some(old) = before.queue.iter().find(|o| o.id == j.id).filter(|o| (&o.params, &o.preset, o.sequence) == (&j.params, &j.preset, j.sequence)) else { continue };
        // (the timeline that it is of is the same object, the colour of the project too: nothing to calculate)
        let same = before.color.rendered() == after.color.rendered() && pn_engine::job::sequence(before, old).zip(pn_engine::job::sequence(after, j)).is_some_and(|(a, b)| Arc::ptr_eq(a, b));
        if same {
            continue;
        }
        let (Some(x), Some(y)) = (will(before, old), will(after, j)) else { continue };
        if x == y {
            continue;
        }
        let (mut words, mut own) = (vec![], vec![]);
        if let (true, Some(a), Some(b)) = (x.size != y.size, x.size, y.size) {
            words.push(format!("{}x{} instead of {}x{}", b.0, b.1, a.0, a.1));
            own.push(format!("size: [{}, {}]", a.0, a.1))
        }
        if let (true, Some(a), Some(b)) = (x.rate != y.rate, &x.rate, &y.rate) {
            words.push(format!("{b} fps instead of {a}"));
            own.push(format!("rate: {a}"))
        }
        if let (true, Some(a), Some(b)) = (x.space != y.space, &x.space, &y.space) {
            words.push(format!("written in {b} instead of {a}"));
            own.push(format!("color_space: {a}"))
        }
        if let (true, Some(a), Some(b)) = (x.peak != y.peak, x.peak, y.peak) {
            words.push(format!("{b} nits instead of {a}"));
            own.push(format!("peak_nits: {a}"))
        }
        if !words.is_empty() {
            let name = pn_engine::job::sequence(after, j).map_or(String::new(), |s| pn_engine::job::file_stem_of(j, after, s));
            out.push((j.id, format!("job:{} '{name}' waits in the queue and follows: {}. render(op=set, job=job:{}, values={{{}}}) keeps what it was", j.id, words.join(", "), j.id, own.join(", "))))
        }
    }
    Follows(out)
}
impl Follows {
    /// Those that were not begun: a render has the project as it was when it began.
    pub fn told(self, app: &App) {
        let wait = |id: Id| app.engine.exporter.status(id).is_none_or(|s| !s.live() && s.state != JobState::Done);
        let v: Vec<String> = self.0.into_iter().filter(|x| wait(x.0)).map(|x| x.1).collect();
        let more = v.len().saturating_sub(6);
        v.into_iter().take(6).for_each(value::warn);
        if more > 0 {
            value::warn(format!("{more} more waiting jobs follow in the same way"))
        }
    }
}
