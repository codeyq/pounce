//! A timeline as it is seen for one of its targets (cm-trims): with the light of the target as the colour settings of the project, and with what the
//! timeline has for it in its own grade and sizing. What clips have comes with their grades (`groups`). Everything behind the plan takes them as any other
//! settings and grades: a picture for a target has an identity of its own, and is kept as one.
use crate::*;

struct Kept {
    of: (ProjectRef, SequenceRef, String),
    made: (ProjectRef, SequenceRef),
}
/// The last ones, most recently used last; what they were made of is kept alive, so equal pointers are equal projects.
static MADE: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
const KEEP: usize = 6;

/// None: it has no target, which is all that this costs.
pub(crate) fn seen(p: &ProjectRef, s: &SequenceRef, o: &RenderOpts) -> Option<(ProjectRef, SequenceRef, RenderOpts)> {
    let t = p.target_of(s)?;
    let opts = RenderOpts { target: t.name.clone(), ..o.clone() };
    let mut m = MADE.lock();
    if let Some(i) = m.iter().rposition(|k| Arc::ptr_eq(&k.of.0, p) && Arc::ptr_eq(&k.of.1, s) && k.of.2 == t.name) {
        let k = m.remove(i);
        let made = k.made.clone();
        m.push(k);
        return Some((made.0, made.1, opts));
    }
    let mut q = Project::clone(p);
    q.color = p.color_of(s).into_owned();
    let mut r = Sequence { output: String::new(), peak_nits: None, target: String::new(), ..(**s).clone() };
    if let Some(x) = pn_model::trims::of(&s.trims, &t.name) {
        if !x.params.is_empty() {
            r.grade = Some(Arc::new(pn_model::trims::graded(r.grade.as_deref(), x)))
        }
        if !x.sizing.is_empty() {
            r.sizing = x.sizing.clone()
        }
    }
    let (q, r) = (Arc::new(q), Arc::new(r));
    m.push(Kept { of: (p.clone(), s.clone(), t.name.clone()), made: (q.clone(), r.clone()) });
    if m.len() > KEEP {
        m.remove(0);
    }
    Some((q, r, opts))
}
