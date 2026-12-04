//! What a title or a graphic looks like, kept as a template (title-templates): its clock, what is set on it, its effects, its grade, its fades, and the transitions at its
//! free ends. What names things of its project does not come along, and is said.
use super::grade::node_later;
use super::primitives::{fresh_fx, fresh_grade};
use super::refit::Met;
use super::shared_nodes::own_nodes;
use crate::comp::{Comp, fresh_comp};
use crate::expr::Who;
use crate::model::*;
use crate::params::ParamSet;
use crate::rich::TextRun;
use crate::validate::clip_errors;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// The clip that it was: its expressions name it.
    #[serde(skip_serializing_if = "dflt")]
    pub clip: Id,
    #[serde(skip_serializing_if = "dflt")]
    pub key_origin: Time,
    #[serde(skip_serializing_if = "dflt")]
    pub life: Beyond,
    #[serde(skip_serializing_if = "dflt")]
    pub fade_in: Time,
    #[serde(skip_serializing_if = "dflt")]
    pub fade_out: Time,
    #[serde(skip_serializing_if = "dflt")]
    pub fade_in_part: Beyond,
    #[serde(skip_serializing_if = "dflt")]
    pub fade_out_part: Beyond,
    #[serde(skip_serializing_if = "dflt")]
    pub video: ParamSet,
    /// Of the title, or of the composition.
    #[serde(skip_serializing_if = "dflt")]
    pub own: ParamSet,
    #[serde(skip_serializing_if = "dflt")]
    pub runs: Vec<TextRun>,
    #[serde(skip_serializing_if = "dflt")]
    pub fx: Vec<Effect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grade: Option<Arc<Grade>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<Transition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tail: Option<Transition>,
    /// That its effects are.
    #[serde(skip_serializing_if = "dflt")]
    pub comps: Vec<Comp>,
}
impl Look {
    /// It is nothing but what is set on it.
    pub fn plain(&self) -> bool {
        Look { clip: 0, video: ParamSet::default(), own: ParamSet::default(), runs: vec![], ..self.clone() } == Look::default()
    }
}
/// What does not come along with a look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Behind {
    /// An effect that is a composition which shows media or a timeline of its project.
    Effect(String),
    /// The external matte of a node.
    Matte,
    /// The grade of its group.
    Group(String),
    /// A transition from or into another clip, or one that a picture of the project drives.
    Transition(&'static str),
    /// The expression of a parameter that follows something else of the project.
    Expression(String),
}
impl Behind {
    pub fn id(&self) -> &'static str {
        match self {
            Behind::Effect(_) => "effect",
            Behind::Matte => "matte",
            Behind::Group(_) => "group",
            Behind::Transition(_) => "transition",
            Behind::Expression(_) => "expression",
        }
    }
    /// Which one it is.
    pub fn name(&self) -> &str {
        match self {
            Behind::Effect(x) | Behind::Group(x) | Behind::Expression(x) => x,
            Behind::Transition(x) => x,
            Behind::Matte => "",
        }
    }
    pub fn text(&self) -> String {
        match self {
            Behind::Effect(x) => format!("the effect '{x}' (it shows media of this project)"),
            Behind::Matte => "the external matte of its grade".into(),
            Behind::Group(x) => format!("the grade of its group '{x}'"),
            Behind::Transition(x) => format!("the transition at its {x}"),
            Behind::Expression(x) => format!("the expression of {x} (it follows something else)"),
        }
    }
}
/// The look of a clip, and what of it stays behind.
pub fn look_of(p: &Project, seq: Id, clip: Id) -> Result<(Look, Vec<Behind>)> {
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?;
    let t = s.video.iter().find(|t| t.clips.iter().any(|c| c.id == clip)).with_context(|| format!("clip:{clip} lies on no track of pictures"))?;
    let c = t.clips.iter().find(|c| c.id == clip).context("clip")?;
    let mut lost = vec![];
    let mut l = Look {
        clip,
        key_origin: c.key_origin,
        life: c.life,
        fade_in: c.fade_in,
        fade_out: c.fade_out,
        fade_in_part: c.fade_in_part,
        fade_out_part: c.fade_out_part,
        video: c.video.clone(),
        own: c.gen_params.clone(),
        runs: c.runs.clone(),
        ..Default::default()
    };
    // a composition that is an effect comes along, unless it shows a medium or a timeline
    for f in &c.fx {
        let g = p.comp(f.comp);
        if f.composed() && g.is_none_or(|g| { let (m, s) = g.sources(); !m.is_empty() || !s.is_empty() }) {
            lost.push(Behind::Effect(g.map_or("", |g| &g.name).into()));
            continue;
        }
        if let Some(g) = g.filter(|g| l.comps.iter().all(|x| x.id != g.id)) {
            l.comps.push(Comp { bin: 0, template: None, ..Comp::clone(g) })
        }
        // (what was measured in its picture is its own)
        l.fx.push(Effect { light: None, ..f.clone() })
    }
    if let Some(g) = &c.grade {
        let mut g = own_nodes(g);
        if crate::mattes::without(&mut g) > 0 {
            lost.push(Behind::Matte)
        }
        l.grade = Some(Arc::new(g))
    }
    if let Some(g) = p.groups.iter().find(|g| c.group != 0 && g.id == c.group && (g.pre.is_some() || g.post.is_some() || !g.fx.is_empty())) {
        lost.push(Behind::Group(g.name.clone()))
    }
    let alone = |at: &dyn Fn(&Clip) -> bool| !t.clips.iter().any(|x| at(x));
    for (x, to, free, what) in [(&c.head, &mut l.head, alone(&|x| x.end() == c.start), "head"), (&c.tail, &mut l.tail, alone(&|x| x.start == c.end()), "tail")] {
        match x {
            Some(x) if free && x.dur <= c.dur && crate::transition::picture(x).is_none() => *to = Some(x.clone()),
            Some(_) => lost.push(Behind::Transition(what)),
            None => {}
        }
    }
    // an expression that follows something else of the project follows nothing elsewhere
    let fx: Vec<Id> = l.fx.iter().map(|f| f.id).collect();
    let nodes: Vec<Id> = l.grade.iter().flat_map(|g| &g.nodes).map(|n| n.id).collect();
    let mine = |w: Who| match w {
        // (what is heard of its own clip is heard of any)
        Who::This | Who::OwnClip | Who::OwnNode(_) | Who::Timeline => true,
        Who::Clip(x) | Who::Title(x) | Who::Generator(x) => x == clip,
        Who::Fx(f) => fx.contains(&f),
        Who::Node(x, n) => x == clip && nodes.contains(&n),
        Who::Comp(..) | Who::Track(_) | Who::Score(_) => false,
    };
    let mut free = |set: &mut ParamSet| {
        let gone: Vec<String> = set.links().filter(|(_, e)| e.refs().iter().any(|r| !mine(r.who))).map(|x| x.0.to_string()).collect();
        for id in gone {
            set.unlink(&id);
            lost.push(Behind::Expression(id))
        }
    };
    free(&mut l.video);
    free(&mut l.own);
    for f in &mut l.fx {
        free(&mut f.params)
    }
    if let Some(g) = l.grade.as_mut().filter(|g| g.nodes.iter().any(|n| n.params.has_links())) {
        Arc::make_mut(g).nodes.iter_mut().for_each(|n| free(&mut n.params))
    }
    lost.dedup();
    Ok((l, lost))
}
/// A clip has the look, with ids of its own; what is set of its composition stays over it.
pub fn looked(p: &mut Project, c: &mut Clip, look: &Look) -> Result<()> {
    let mut comps: HashMap<Id, Id> = HashMap::new();
    for g in &look.comps {
        let x = fresh_comp(p, g);
        comps.insert(g.id, p.add_comp(x));
    }
    let set = std::mem::take(&mut c.gen_params);
    (c.video, c.gen_params, c.runs) = (look.video.clone(), look.own.clone(), look.runs.clone());
    if c.kind == ClipKind::Comp {
        for v in set.iter() {
            c.gen_params.unlink(&v.id);
        }
        c.gen_params.merge(&set)
    }
    (c.key_origin, c.life) = (look.key_origin, look.life);
    c.fade_in = look.fade_in.min(c.dur);
    c.fade_out = look.fade_out.min(c.dur - c.fade_in);
    let part = |t: Time, x: Beyond| if t.0 > 0 { x } else { Beyond::default() };
    (c.fade_in_part, c.fade_out_part) = (part(c.fade_in, look.fade_in_part), part(c.fade_out, look.fade_out_part));
    c.fx = look.fx.clone();
    for f in &mut c.fx {
        if f.composed() {
            f.comp = *comps.get(&f.comp).context("the template lacks the composition of an effect")?
        }
        fresh_fx(p, f)
    }
    c.grade = look.grade.as_ref().map(|g| Arc::new(fresh_grade(p, g)));
    let short = |t: &Option<Transition>| t.as_ref().filter(|t| t.comp == 0).map(|t| Transition { dur: t.dur.min(c.dur), ..t.clone() });
    (c.head, c.tail) = (short(&look.head), short(&look.tail));
    let was = Clip { id: look.clip, fx: look.fx.clone(), grade: look.grade.clone(), ..Default::default() };
    crate::links::follow_copies(vec![(&was, c)]);
    Ok(())
}
/// An effect whose keyframes count from another moment.
pub(super) fn later(f: &Effect, by: Time) -> Effect {
    let mut f = f.clone();
    if by.0 != 0 {
        f.params.map_key_times(|t| t + by);
        f.mask_params.map_key_times(|t| t + by);
        for m in &mut f.masks {
            Arc::make_mut(m).states.iter_mut().for_each(|s| s.t = s.t + by)
        }
    }
    f
}
/// The same of a clip in a timeline. `frame`: of the timeline that the look comes from.
pub fn put_look(p: &mut Project, seq: Id, clip: Id, look: &Look, frame: Option<(u32, u32)>) -> Result<()> {
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?.clone();
    let t = s.video.iter().find(|t| t.clips.iter().any(|c| c.id == clip)).with_context(|| format!("clip:{clip} lies on no track of pictures"))?;
    let was = t.clips.iter().find(|c| c.id == clip).context("clip")?;
    let (was, before) = (Clip::clone(was), t.clips.iter().any(|x| x.end() == was.start));
    let mut c = was.clone();
    looked(p, &mut c, look)?;
    // (where another clip ends it would come out of that one)
    if before {
        c.head = None
    }
    if let Some(from) = frame {
        let mut met = Met::new(p, from, &s, std::iter::once(&c));
        met.clip(p, &mut c);
        met.told(seq)
    }
    // a clip whose place the template takes keeps what was done to it: its effects behind those of the template, its grade, its fades, its transitions
    let by = c.key_origin - was.key_origin;
    c.fx.extend(was.fx.iter().map(|f| later(f, by)));
    if let Some(g) = &was.grade {
        c.grade = Some(if by.0 == 0 { g.clone() } else { Arc::new(Grade { nodes: g.nodes.iter().map(|n| node_later(n, by)).collect(), ..Grade::clone(g) }) })
    }
    if was.fade_in.0 > 0 {
        (c.fade_in, c.fade_in_part) = (was.fade_in, was.fade_in_part)
    }
    if was.fade_out.0 > 0 {
        (c.fade_out, c.fade_out_part) = (was.fade_out, was.fade_out_part)
    }
    c.fade_out = c.fade_out.min(c.dur - c.fade_in);
    (c.head, c.tail) = (was.head.or(c.head), was.tail.or(c.tail));
    let bad = clip_errors(p, &s, TrackKind::Video, &c);
    ensure!(bad.is_empty(), "the template has no readable look: {}", bad.join("; "));
    *p.clip_mut(seq, clip)? = c;
    Ok(())
}
