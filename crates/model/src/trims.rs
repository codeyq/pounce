//! Deliverables of one timeline (cm-trims): targets, each with the light it is made for, and what clips and the timeline have for one of them beside their
//! grades: a corrector behind everything else, with a sizing. The timeline says which target is seen; what is rendered for it is what is seen.
use crate::*;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

fn dflt<T: Default + PartialEq>(x: &T) -> bool {
    *x == T::default()
}

/// A target: what `ColorSettings` has for it in place of the project's.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Target {
    pub name: String,
    /// Output space id.
    pub output: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_nits: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paper_white: Option<f32>,
    /// "" = as the project has it, else what `ColorSettings::gamut_limit` takes; "none": no limit.
    #[serde(skip_serializing_if = "dflt")]
    pub gamut_limit: String,
    /// "" = the project's rendering.
    #[serde(skip_serializing_if = "dflt")]
    pub drt: String,
}
/// What a clip, or a timeline, has for a target.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Trim {
    pub target: String,
    /// schemas::node() of the corrector behind its grade, its sizing among them. Still: nothing of it moves.
    #[serde(skip_serializing_if = "dflt")]
    pub params: ParamSet,
    /// Of a timeline: schemas::output_sizing() in place of its own (empty: its own).
    #[serde(skip_serializing_if = "dflt")]
    pub sizing: ParamSet,
}
impl Trim {
    pub fn is_empty(&self) -> bool {
        self.params.is_empty() && self.sizing.is_empty()
    }
}
/// Targets of a project, at most.
pub const MOST: usize = 32;
/// The node that a trim is (no node of a project has this number).
pub const NODE: Id = Id::MAX - 0x7219;

/// Takes out what is as it is by itself.
pub fn clean(ps: &mut ParamSet, s: &ParamSchema) {
    let same: Vec<&str> = s.defs.iter().filter(|d| !d.auto && ps.iter().any(|p| &*p.id == d.id) && !ps.animated(d.id) && ps.text(d.id).is_empty() && ps.value(s, d.id, Time::ZERO) == d.def).map(|d| d.id).collect();
    same.into_iter().for_each(|id| ps.reset(id))
}
/// What one of a list has for a target.
pub fn of<'a>(list: &'a [Arc<Trim>], target: &str) -> Option<&'a Arc<Trim>> {
    list.iter().find(|t| !target.is_empty() && t.target == target)
}
/// Changes what one has for a target; a trim of which nothing is left goes.
pub fn change<R>(list: &mut Vec<Arc<Trim>>, target: &str, f: impl FnOnce(&mut Trim) -> Result<R>) -> Result<R> {
    let at = list.iter().position(|t| t.target == target);
    let mut t = at.map_or_else(|| Trim { target: target.into(), ..Default::default() }, |i| Trim::clone(&list[i]));
    let r = f(&mut t)?;
    ensure!(!t.params.any_animated() && !t.sizing.any_animated(), "a trim has no keyframes: it is one value for the whole clip");
    match at {
        Some(i) if t.is_empty() => {
            list.remove(i);
        }
        Some(i) => list[i] = Arc::new(t),
        None if t.is_empty() => {}
        None => {
            list.push(Arc::new(t));
            list.sort_by(|a, b| a.target.cmp(&b.target))
        }
    }
    Ok(r)
}
/// A grade with a trim behind it.
pub fn graded(g: Option<&Grade>, t: &Trim) -> Grade {
    let node = Node { id: NODE, label: t.target.clone(), inputs: vec![0], params: t.params.clone(), ..Default::default() };
    let own = Grade { nodes: vec![node], output: NODE, ..Default::default() };
    match g {
        // (its pipeline stays its own)
        Some(g) => Grade { pipeline: g.pipeline.clone(), ..crate::edit::chain(g, &own) },
        None => own,
    }
}
impl Project {
    pub fn target(&self, name: &str) -> Option<&Target> {
        self.targets.iter().find(|t| !name.is_empty() && t.name == name)
    }
    /// The target that a timeline is seen for.
    pub fn target_of(&self, s: &Sequence) -> Option<&Target> {
        self.target(&s.target)
    }
    /// Takes a target away, with all that was made for it.
    pub fn drop_target(&mut self, name: &str) {
        self.targets.retain(|t| t.name != name);
        let all: Vec<Id> = self.sequences.keys().copied().collect();
        for id in all {
            let Some(s) = self.sequences.get(&id) else { continue };
            let here = |c: &ClipRef| c.trims.iter().any(|t| t.target == name);
            if s.target != name && !s.trims.iter().any(|t| t.target == name) && !s.video.iter().any(|t| t.clips.iter().any(here)) {
                continue;
            }
            let Ok(s) = self.seq_mut(id) else { continue };
            s.trims.retain(|t| t.target != name);
            if s.target == name {
                s.target.clear()
            }
            for t in s.video.iter_mut().filter(|t| t.clips.iter().any(here)) {
                for c in Arc::make_mut(t).clips.iter_mut().filter(|c| here(c)) {
                    Arc::make_mut(c).trims.retain(|t| t.target != name)
                }
            }
        }
    }
}
impl ColorSettings {
    /// These for a target.
    pub fn for_target(&mut self, t: &Target) {
        self.output = t.output.clone();
        if let Some(p) = t.peak_nits {
            self.peak_nits = p
        }
        if let Some(w) = t.paper_white {
            self.paper_white = w
        }
        match &*t.gamut_limit {
            "" => {}
            "none" => self.gamut_limit.clear(),
            g => self.gamut_limit = g.into(),
        }
        if !t.drt.is_empty() {
            self.drt = t.drt.clone()
        }
    }
}
