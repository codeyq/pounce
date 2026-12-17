//! Parameter links: values that are made by an expression (`expr`) over other parameters. A link stays beside the parameter's own value, which
//! is what counts while the link is off or broken. References form a graph without circles (`circles`, part of `validate`).
use crate::comp::Comp;
use crate::expr::{Ask, Env, Expr, HEARD, MAX_INSIDE, MAX_WORK, Ref, Told, Val, Var, Who};
use crate::heard;
use crate::model::*;
use crate::params::*;
use crate::schemas;
use pn_base::*;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

pub(crate) type Links = Option<Arc<BTreeMap<Arc<str>, Arc<Expr>>>>;
/// References that lead to each other.
const MAX_CHAIN: usize = 32;
/// Parameters looked at for one value.
const BUDGET: u32 = 4096;

impl ParamSet {
    pub fn link(&self, id: &str) -> Option<&Arc<Expr>> {
        self.links.as_ref().and_then(|l| l.get(id))
    }
    pub fn has_links(&self) -> bool {
        self.links.is_some()
    }
    pub fn links(&self) -> impl Iterator<Item = (&Arc<str>, &Arc<Expr>)> {
        self.links.iter().flat_map(|l| l.iter())
    }
    /// The value of a parameter is made by an expression from now on. Its own value stays.
    pub fn set_link(&mut self, s: &ParamSchema, id: &str, text: &str) -> Result<()> {
        let d = s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id))?;
        ensure!(!text.trim().is_empty(), "{}: the expression is empty; null removes a link", d.id);
        // (one that a macro, a recipe or a script of 0.4.x gives speaks the numbers of then: versions before 8 read it so)
        let (text, older) = if crate::spoken::of_04() { (crate::older_numbers::link_of_04(s.id, d.id, text.trim()), Some(text.trim())) } else { (text.trim().to_string(), None) };
        let e = Expr::said(&text, older.filter(|o| *o != text));
        if let Some(why) = e.error() {
            bail!("{}: {why}", d.id)
        }
        self.keep(id, e);
        Ok(())
    }
    /// As a file says it, also when it cannot be read.
    pub(crate) fn keep_link(&mut self, id: &str, text: &str) {
        self.keep(id, Expr::new(text))
    }
    /// The same with what versions before 8 read of it (`Expr::older`).
    pub(crate) fn keep_said(&mut self, id: &str, e: Expr) {
        self.keep(id, e)
    }
    fn keep(&mut self, id: &str, e: Expr) {
        Arc::make_mut(self.links.get_or_insert_with(Default::default)).insert(id.into(), Arc::new(e));
    }
    pub fn unlink(&mut self, id: &str) -> bool {
        let Some(l) = self.links.as_mut().filter(|l| l.contains_key(id)) else { return false };
        Arc::make_mut(l).remove(id);
        if l.is_empty() {
            self.links = None
        }
        true
    }
    pub(crate) fn merge_links(&mut self, o: &ParamSet) {
        // a value that comes without a link replaces one that has one
        for v in o.iter().filter(|v| o.link(&v.id).is_none()) {
            self.unlink(&v.id);
        }
        for (id, e) in o.links() {
            Arc::make_mut(self.links.get_or_insert_with(Default::default)).insert(id.clone(), e.clone());
        }
    }
    /// Takes over the value of another set, under another name.
    pub(crate) fn adopt(&mut self, id: &str, from: &ParamSet, as_id: &str) {
        self.adopt_value(id, from.find(as_id));
        let digits = [id, as_id].map(crate::exact::digits);
        if self.find(&digits[0]).is_some() || from.find(&digits[1]).is_some() {
            self.adopt_value(&digits[0], from.find(&digits[1]))
        }
        self.unlink(id);
        if let Some(e) = from.link(as_id) {
            Arc::make_mut(self.links.get_or_insert_with(Default::default)).insert(id.into(), e.clone());
        }
    }
    pub(crate) fn map_links(&mut self, f: &dyn Fn(&Expr) -> Expr) {
        if let Some(l) = self.links.as_mut().filter(|l| l.values().any(|e| !e.refs().is_empty())) {
            Arc::make_mut(l).values_mut().for_each(|e| *e = Arc::new(f(e)))
        }
    }
    pub(crate) fn links_without_values(&self, mut f: impl FnMut(&str, &Expr)) {
        self.links().filter(|(id, _)| self.find(id).is_none()).for_each(|(id, e)| f(id, e))
    }
    pub(crate) fn apply_link(
        &mut self,
        s: &ParamSchema,
        id: &str,
        link: &Value,
        value: Option<&Value>,
        key: Option<Time>,
    ) -> Result<Applied> {
        let done = match value {
            Some(v) => {
                ensure!(v.get("link").is_none(), "{id}: a value inside of a link has no link of its own");
                self.apply_json(s, id, v, key)?
            }
            None => Applied::default(),
        };
        match link {
            Value::Null => {
                self.unlink(id);
            }
            Value::String(t) => {
                linkable(s)?;
                self.set_link(s, id, t)?
            }
            x => bail!("{id}: a link is a text, not {x}"),
        }
        Ok(done)
    }
}

// ------------------------------------------------------------------ objects
/// An object whose parameters can be linked and referred to.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    /// Transform and composite of a clip.
    Clip(Id),
    Fx(Id),
    /// Title text, generator, published parameters of a composition.
    Own(Id),
    Node(Id, Id),
    Comp(Id, Id),
}
impl Owner {
    pub fn address(&self) -> String {
        match self {
            Owner::Clip(c) => format!("clip:{c}"),
            Owner::Fx(i) => format!("fx:{i}"),
            Owner::Own(c) => format!("title:{c}"),
            Owner::Node(c, n) => format!("node:{c}/{n}"),
            Owner::Comp(c, n) => format!("comp:{c}/{n}"),
        }
    }
}
/// The parameters of a title, a generator or a composition on a clip.
pub fn own_schema(p: &Project, c: &Clip) -> Option<&'static ParamSchema> {
    match c.kind {
        ClipKind::Title => Some(schemas::title()),
        ClipKind::Generator => schemas::generator(&c.generator),
        ClipKind::Comp => p.comps.get(&c.comp).map(|g| g.published_schema()),
        _ => None,
    }
}
pub fn fx_schema(p: &Project, f: &Effect) -> Option<&'static ParamSchema> {
    match f.kind.as_str() {
        "comp" => p.comps.get(&f.comp).map(|g| g.published_schema()),
        k => schemas::video_fx(k),
    }
}
/// Whether anything that is drawn of a clip is linked (its compositions apart).
pub fn linked(c: &Clip) -> bool {
    c.video.has_links()
        || c.gen_params.has_links()
        || c.fx.iter().any(|f| f.params.has_links())
        || c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|n| n.params.has_links()))
}
pub fn comp_linked(c: &Comp) -> bool {
    c.nodes.iter().any(|n| n.params.has_links() || n.inner.as_ref().is_some_and(|g| comp_linked(g)))
}
/// The clip that uses a composition, and how its time runs: `ct` is comp time at timeline time `tl`, `speed` comp seconds per second.
#[derive(Copy, Clone)]
pub struct User<'a> {
    pub clip: &'a Clip,
    /// The effect that uses it; None: it is the picture of the clip.
    pub fx: Option<Id>,
    pub comp: Id,
    pub tl: Time,
    pub ct: Time,
    pub speed: f64,
}
/// Comp time of a clip at a moment (K-5): the source time where there is a source, else the local time of the clip.
pub fn comp_time(p: &Project, c: &Clip, tl: Time) -> Time {
    comp_clock(p, c, tl).0
}
/// The same, with comp seconds per second. A template whose length is its own is fitted into its clip.
pub fn comp_clock(p: &Project, c: &Clip, tl: Time) -> (Time, f64) {
    if c.has_source() {
        return (c.source_time(tl), c.speed_at(tl));
    }
    match p.comp(c.comp).filter(|g| c.kind == ClipKind::Comp && g.duration.0 > 0) {
        Some(g) => {
            let (from, long) = c.life_run();
            g.fitted(tl - from, long)
        }
        None => (c.local_time(tl), 1.0),
    }
}
impl<'a> User<'a> {
    pub fn new(p: &Project, clip: &'a Clip, fx: Option<Id>, comp: Id, tl: Time) -> User<'a> {
        let (mut ct, mut speed) = comp_clock(p, clip, tl);
        // an effect that has a length of its own is fitted into its clip, as a picture that has one is
        if fx.is_some()
            && let Some(g) = p.comp(comp).filter(|g| g.role == crate::comp::CompRole::Effect && g.duration.0 > 0)
        {
            let (from, long) = clip.life_run();
            (ct, speed) = g.fitted(tl - from, long)
        }
        User { clip, fx, comp, tl, ct, speed }
    }
    /// Timeline time at which comp time is `ct`.
    fn back(&self, ct: Time) -> Time {
        if self.speed.abs() < 1e-9 { self.tl } else { self.tl + (ct - self.ct).mul_f64(1.0 / self.speed) }
    }
}
/// A moment in a timeline; in a composition also its own time.
#[derive(Copy, Clone, PartialEq, Eq, Hash)]
struct At {
    tl: Time,
    ct: Option<(Id, Time)>,
}
type Rv = std::result::Result<Val, String>;

/// Evaluates linked parameters of one timeline at one moment.
pub struct Eval<'a> {
    p: &'a Project,
    seq: &'a Sequence,
    user: Option<User<'a>>,
    memo: RefCell<HashMap<(Owner, Arc<str>, At), Rv>>,
    stack: RefCell<Vec<(Owner, Arc<str>)>>,
    left: Cell<u32>,
    /// Operations that are left, and how deep it is now.
    work: Cell<u32>,
    inside: Cell<u32>,
    /// What could not be done as the links ask.
    problems: RefCell<Vec<String>>,
    /// Where this timeline is shown: clips of others.
    above: std::cell::OnceCell<Vec<(&'a Sequence, &'a Clip)>>,
}
/// Where a parameter set is found.
#[derive(Copy, Clone)]
struct Set<'a> {
    set: &'a ParamSet,
    schema: &'static ParamSchema,
}
impl<'a> Eval<'a> {
    pub fn new(p: &'a Project, seq: &'a Sequence) -> Eval<'a> {
        Eval {
            p,
            seq,
            user: None,
            memo: Default::default(),
            stack: Default::default(),
            left: Cell::new(BUDGET),
            work: Cell::new(MAX_WORK),
            inside: Cell::new(0),
            problems: Default::default(),
            above: Default::default(),
        }
    }
    /// For the nodes of a composition as one clip uses it.
    pub fn of_comp(p: &'a Project, seq: &'a Sequence, user: User<'a>) -> Eval<'a> {
        Eval { user: Some(user), ..Eval::new(p, seq) }
    }
    pub fn problems(&self) -> Vec<String> {
        self.problems.take()
    }
    /// The timeline that has something, and the moment there: this one, else one that shows it, at the time at which it does. (What went into a compound clip goes on
    /// following what stayed outside.)
    fn reach(&self, has: &dyn Fn(&Sequence) -> bool, t: Time) -> Option<(&'a Sequence, Time)> {
        let mut all = vec![(self.seq, t)];
        for deep in 0..MAX_TIMELINES {
            let &(s, t) = all.get(deep)?;
            if has(s) {
                return Some((s, t));
            }
            let found;
            let of: &[(&Sequence, &Clip)] = if deep == 0 { self.above.get_or_init(|| shown_in(self.p, s.id)) } else { found = shown_in(self.p, s.id); &found };
            let shows = |c: &Clip| { let (a, b) = c.source_range(); (a..b.max(a + Time(1))).contains(&t) };
            let &(s, c) = of.iter().find(|x| shows(x.1)).or(of.first())?;
            all.push((s, moment(c, t)))
        }
        None
    }
    /// The same of what a parameter belongs to: its value there.
    fn above(&self, o: Owner, id: &Arc<str>, at: At) -> Option<Rv> {
        let has = |s: &Sequence| match o {
            Owner::Clip(c) | Owner::Own(c) | Owner::Node(c, _) => s.clip(c).is_some(),
            Owner::Fx(f) => s.video.iter().flat_map(|t| &t.clips).any(|c| c.fx.iter().any(|x| x.id == f)),
            Owner::Comp(..) => false,
        };
        let (s, tl) = self.reach(&has, at.tl).filter(|x| x.0.id != self.seq.id)?;
        // (limits are of all of it)
        let e = Eval { left: self.left.clone(), work: self.work.clone(), inside: self.inside.clone(), ..Eval::new(self.p, s) };
        let v = e.get(o, id, At { tl, ct: None });
        self.left.set(e.left.get());
        self.work.set(e.work.get());
        e.problems().into_iter().for_each(|x| self.problem(x));
        Some(v)
    }
    fn clip(&self, id: Id) -> Option<&'a Clip> {
        if let Some(u) = self.user.filter(|u| u.clip.id == id) {
            return Some(u.clip);
        }
        self.seq.clip(id).map(|c| &**c)
    }
    fn clip_of_fx(&self, id: Id) -> Option<&'a Clip> {
        if let Some(u) = self.user.filter(|u| u.clip.fx.iter().any(|f| f.id == id)) {
            return Some(u.clip);
        }
        self.seq.video.iter().flat_map(|t| &t.clips).find(|c| c.fx.iter().any(|f| f.id == id)).map(|c| &**c)
    }
    fn set(&self, o: Owner) -> Option<Set<'a>> {
        Some(match o {
            Owner::Clip(id) => {
                let c = self.clip(id)?;
                Set { set: &c.video, schema: schemas::clip_video() }
            }
            Owner::Own(id) => {
                let c = self.clip(id)?;
                Set { set: &c.gen_params, schema: own_schema(self.p, c)? }
            }
            Owner::Fx(id) => {
                let c = self.clip_of_fx(id)?;
                let f = c.fx.iter().find(|f| f.id == id)?;
                Set { set: &f.params, schema: fx_schema(self.p, f)? }
            }
            Owner::Node(id, n) => {
                let c = self.clip(id)?;
                let n = c.grade.as_ref()?.node(n)?;
                Set { set: &n.params, schema: n.schema() }
            }
            Owner::Comp(id, n) => {
                let n = self.p.comps.get(&id)?.find(n)?;
                Set { set: &n.params, schema: n.schema()? }
            }
        })
    }
    /// The clip whose local time and whose `@clip` an owner means.
    fn home(&self, o: Owner) -> Option<&'a Clip> {
        match o {
            Owner::Clip(c) | Owner::Own(c) | Owner::Node(c, _) => self.clip(c),
            Owner::Fx(f) => self.clip_of_fx(f),
            Owner::Comp(id, _) => self.user.filter(|u| u.comp == id).map(|u| u.clip).or_else(|| self.first_user(id)),
        }
    }
    fn first_user(&self, comp: Id) -> Option<&'a Clip> {
        let uses = |c: &&ClipRef| (c.kind == ClipKind::Comp && c.comp == comp) || c.fx.iter().any(|f| f.comp == comp) || c.transition_comps().any(|i| i == comp);
        self.seq.video.iter().flat_map(|t| &t.clips).find(uses).map(|c| &**c)
    }
    /// The time an owner's parameters are evaluated at.
    fn time(&self, o: Owner, at: At) -> Time {
        match o {
            Owner::Comp(id, _) => match at.ct {
                Some((c, t)) if c == id => t,
                _ => self.home(o).map_or(at.tl, |c| comp_time(self.p, c, at.tl)),
            },
            _ => self.home(o).map_or(at.tl, |c| c.local_time(at.tl)),
        }
    }
    fn at(&self, tl: Time, ct: Option<Time>) -> At {
        match (self.user, ct) {
            (Some(u), Some(t)) => At { tl: u.back(t), ct: Some((u.comp, t)) },
            _ => At { tl, ct: None },
        }
    }
    /// Every value has the same limits, whatever was asked before.
    fn afresh(&self) {
        self.left.set(BUDGET);
        self.work.set(MAX_WORK);
        self.inside.set(0)
    }
    /// The value of a parameter, links followed.
    pub fn value(&self, o: Owner, id: &str, tl: Time) -> Rv {
        self.afresh();
        self.get(o, &id.into(), self.at(tl, None))
    }
    fn get(&self, o: Owner, id: &Arc<str>, at: At) -> Rv {
        let key = (o, id.clone(), at);
        if let Some(v) = self.memo.borrow().get(&key) {
            return v.clone();
        }
        if self.left.get() == 0 {
            return Err(format!("it depends on more than {BUDGET} parameters"));
        }
        self.left.set(self.left.get() - 1);
        let here = (o, id.clone());
        if self.stack.borrow().contains(&here) {
            return Err(format!("{}.{id} depends on itself", o.address()));
        }
        if self.stack.borrow().len() >= MAX_CHAIN {
            return Err(format!("references follow each other more than {MAX_CHAIN} times"));
        }
        self.stack.borrow_mut().push(here);
        let v = self.fresh(o, id, at);
        self.stack.borrow_mut().pop();
        // (what came out of a limit is not the value: the next one begins afresh)
        if self.left.get() > 0 && self.work.get() > 0 {
            self.memo.borrow_mut().insert(key, v.clone());
        }
        v
    }
    fn fresh(&self, o: Owner, id: &Arc<str>, at: At) -> Rv {
        // what a user of the composition or a group around it says
        if let Some((over, pid)) = self.overridden(o, id) {
            return self.get(over, &pid, at);
        }
        let (s, d) = match self.def(o, id) {
            Ok(x) => x,
            Err(why) => return self.above(o, id, at).unwrap_or(Err(why)),
        };
        let own = || self.own(o, id, at).unwrap_or(Val::num(0.0));
        let Some(e) = s.set.link(id).filter(|_| !s.set.is_off(id)) else { return Ok(own()) };
        let env = Scope { e: self, o, id, at, own: &own };
        let deep = self.inside.get();
        let v = e.eval(&env).and_then(|v| typed(d, v)).map(|v| spoken(crate::spoken::table(s.schema.id, id), v, true));
        // (an error leaves it where it was found)
        self.inside.set(deep);
        Ok(match v {
            Ok(v) => v,
            Err(why) => {
                self.problem(format!("{}.{id}: link: {why}; its own value is used", o.address()));
                own()
            }
        })
    }
    /// How a parameter is spoken (G-52a).
    fn spoken(&self, o: Owner, id: &str) -> crate::spoken::Spoken {
        self.set(o).map_or(crate::spoken::Spoken::SAME, |s| crate::spoken::table(s.schema.id, id))
    }
    /// A value of a parameter (`value`) as it is spoken.
    pub fn shown(&self, o: Owner, id: &str, v: Val) -> Val {
        spoken(self.spoken(o, id), v, false)
    }
    fn def(&self, o: Owner, id: &str) -> std::result::Result<(Set<'a>, &'static ParamDef), String> {
        let s = self.set(o).ok_or_else(|| format!("{} is not there (any more)", o.address()))?;
        let i = s.schema.find(id).ok_or_else(|| format!("{} has no parameter '{id}'", o.address()))?;
        Ok((s, &s.schema.defs[i]))
    }
    /// Its own value at a moment, whatever makes it.
    fn own(&self, o: Owner, id: &str, at: At) -> Rv {
        let (s, d) = self.def(o, id)?;
        Ok(match d.ty {
            ParamType::Str => Val::Text(s.set.text(d.id).to_string()),
            t => match crate::exact::number(s.set, d) {
                Some(x) => Val::num(x),
                None => Val::Num(s.set.value(s.schema, d.id, self.time(o, at)).map(f64::from), t.comps()),
            },
        })
    }
    fn problem(&self, s: String) {
        let mut p = self.problems.borrow_mut();
        if !p.contains(&s) && p.len() < 64 {
            p.push(s)
        }
    }
    /// The published parameter that stands for a parameter of a composition, when somebody gave it a value.
    fn overridden(&self, o: Owner, id: &Arc<str>) -> Option<(Owner, Arc<str>)> {
        let Owner::Comp(cid, n) = o else { return None };
        let c = self.p.comps.get(&cid)?;
        let name =
            |g: &'a Comp| g.published.iter().filter(move |x| x.node == n && *x.param == **id).map(|x| Arc::<str>::from(x.id.as_str()));
        let given = |set: &ParamSet, x: &str| set.find(x).is_some() || set.link(x).is_some();
        // groups around it, from the innermost
        for g in c.path_to(n)?.into_iter().rev() {
            let group = c.find(g)?;
            if let Some(x) = group.inner.as_deref().and_then(|i| name(i).find(|x| given(&group.params, x))) {
                return Some((Owner::Comp(cid, g), x));
            }
        }
        let u = self.user.filter(|u| u.comp == cid)?;
        let (owner, set) = match u.fx {
            Some(f) => (Owner::Fx(f), &u.clip.fx.iter().find(|x| x.id == f)?.params),
            None => (Owner::Own(u.clip.id), &u.clip.gen_params),
        };
        name(c).find(|x| given(set, x)).map(|x| (owner, x))
    }
    fn resolve(&self, o: Owner, r: &Ref) -> std::result::Result<Owner, String> {
        absolute(o, r, &|| self.home(o).map(|c| c.id))
    }
    /// A set with values instead of links, right around `tl`: three keys one step apart, so that motion blur sees the motion.
    fn baked(&self, o: Owner, set: &ParamSet, s: &'static ParamSchema, ids: &[Arc<str>], moments: [At; 3]) -> ParamSet {
        let mut out = set.clone();
        for id in ids {
            out.unlink(id);
            let Some(d) = s.def(id) else { continue };
            if d.ty == ParamType::Str {
                if let Ok(Val::Text(t)) = self.get(o, id, moments[1]) {
                    out.set_text(d.id, &t)
                }
                continue;
            }
            let v: Vec<[f32; 4]> = moments
                .iter()
                .map(|m| {
                    self.afresh();
                    self.number(o, id, d, *m)
                })
                .collect();
            let times = moments.map(|m| self.time(o, m));
            let still = v[0] == v[1] && v[1] == v[2] || times[0] >= times[1] || times[1] >= times[2] || d.ty.discrete();
            let off = out.is_off(id);
            let r = if still {
                out.clear_keys(s, id, times[1]);
                out.set(s, d.id, v[1], None)
            } else {
                out.replace_keys(s, d.id, times.iter().zip(&v).map(|(t, v)| Keyframe::vec(*t, *v)).collect())
            };
            if r.is_err() && !off {
                out.reset(id)
            }
        }
        out
    }
    fn number(&self, o: Owner, id: &Arc<str>, d: &ParamDef, at: At) -> [f32; 4] {
        match self.get(o, id, at) {
            Ok(Val::Num(x, _)) => {
                let mut v: [f32; 4] = std::array::from_fn(|c| if c < d.ty.comps() { (x[c] as f32).clamp(d.min, d.max) } else { 0.0 });
                if d.ty.discrete() {
                    v[0] = v[0].round()
                }
                v
            }
            Ok(_) => d.def,
            Err(why) => {
                self.problem(format!("{}.{id}: link: {why}; its default is used", o.address()));
                d.def
            }
        }
    }
    /// A set of parameters at timeline time `tl` with its links resolved; `frame`: how far apart the keys are. None: nothing is linked.
    pub fn plain(&self, o: Owner, set: &ParamSet, s: &'static ParamSchema, tl: Time, frame: Time) -> Option<ParamSet> {
        if !set.has_links() {
            return None;
        }
        let ids: Vec<Arc<str>> = set.links().map(|l| l.0.clone()).filter(|id| !set.is_off(id)).collect();
        self.afresh();
        let m = [tl - frame, tl, tl + frame].map(|t| self.at(t, None));
        Some(self.baked(o, set, s, &ids, m))
    }
    /// The parameters of a node of the composition at comp time `ct`: links, groups and published values resolved. None: as they are.
    pub fn node(&self, comp: Id, n: &crate::comp::CompNode, ct: Time, frame: Time) -> Option<ParamSet> {
        let o = Owner::Comp(comp, n.id);
        let s = n.schema()?;
        let mut ids: Vec<Arc<str>> = n.params.links().map(|l| l.0.clone()).filter(|id| !n.params.is_off(id)).collect();
        let c = self.p.comps.get(&comp)?;
        if let Some(g) = c.graph_of(n.id) {
            for x in g.published.iter().filter(|x| x.node == n.id) {
                let id: Arc<str> = x.param.as_str().into();
                if !ids.contains(&id) && self.overridden(o, &id).is_some() {
                    ids.push(id)
                }
            }
        }
        if ids.is_empty() {
            return None;
        }
        self.afresh();
        let m = [ct - frame, ct, ct + frame].map(|t| self.at(t, Some(t)));
        Some(self.baked(o, &n.params, s, &ids, m))
    }
}
/// An expression speaks the numbers that people and commands speak (G-52a): what it reads of a parameter is the spoken number, and what it gives
/// one is that parameter's spoken number (`keep`: made the kept one again).
fn spoken(s: crate::spoken::Spoken, v: Val, keep: bool) -> Val {
    match v {
        Val::Num(x, n) if !s.same() => Val::Num(x.map(|x| if keep { s.keep(x) } else { s.show(x) }), n),
        v => v,
    }
}
/// What fits into a parameter: as many numbers as it has, one for all, or a text.
fn typed(d: &ParamDef, v: Val) -> Rv {
    match (d.ty, v) {
        (ParamType::Str, Val::Text(t)) => Ok(Val::Text(t)),
        (ParamType::Str, Val::Num(..)) => Err("a text is needed: text(number, decimals) makes one".into()),
        (_, Val::Text(_)) => Err("a number is needed, not a text".into()),
        (t, Val::Num(x, n)) => {
            let k = t.comps();
            if n == k {
                Ok(Val::Num(x, n))
            } else if n == 1 {
                Ok(Val::Num([x[0]; 4], k))
            } else if t == ParamType::Color && n == 3 {
                Ok(Val::Num([x[0], x[1], x[2], 1.0], 4))
            } else {
                Err(format!("{k} numbers are needed, not {n}: use vec(...) or a component (.x)"))
            }
        }
    }
}
fn absolute(o: Owner, r: &Ref, home: &dyn Fn() -> Option<Id>) -> std::result::Result<Owner, String> {
    Ok(match (r.who, o) {
        (Who::This, _) => o,
        (Who::OwnClip, _) => Owner::Clip(home().ok_or("it is not in a clip here")?),
        (Who::OwnNode(n), Owner::Comp(c, _)) => Owner::Comp(c, n),
        (Who::OwnNode(_), _) => return Err("@comp/… is for the nodes of a composition; use @comp:5/7".into()),
        (Who::Clip(c), _) => Owner::Clip(c),
        (Who::Fx(f), _) => Owner::Fx(f),
        (Who::Title(c) | Who::Generator(c), _) => Owner::Own(c),
        (Who::Node(c, n), _) => Owner::Node(c, n),
        (Who::Comp(c, n), _) => Owner::Comp(c, n),
        (Who::Track(_) | Who::Timeline | Who::Score(_), _) => return Err(format!("{} has no parameters here: it has what is heard and played", r.who.address())),
    })
}
struct Scope<'e, 'a> {
    e: &'e Eval<'a>,
    o: Owner,
    id: &'e Arc<str>,
    at: At,
    own: &'e dyn Fn() -> Val,
}
impl Env for Scope<'_, '_> {
    fn var(&self, v: Var) -> Rv {
        let t = self.e.time(self.o, self.at);
        let rate = self.e.seq.rate;
        Ok(match v {
            Var::Value => return Ok(spoken(self.e.spoken(self.o, self.id), (self.own)(), false)),
            Var::Time => Val::num(t.secs()),
            Var::Frame => Val::num(rate.to_frame_round(t) as f64),
            Var::Fps => Val::num(rate.fps()),
            Var::Width => Val::num(self.e.seq.width as f64),
            Var::Height => Val::num(self.e.seq.height as f64),
            Var::Duration => Val::num(self.e.home(self.o).map_or(0.0, |c| c.life_run().1.secs())),
            // how far it is into that, whatever its footage does
            Var::Elapsed => Val::num(self.e.home(self.o).map_or(self.at.tl, |c| self.at.tl - c.life_run().0).secs()),
        })
    }
    fn get(&self, r: &Ref) -> Rv {
        if r.is_signal() {
            return self.signal(r, None).map(|t| match t {
                Told::Number(x) => Val::num(x),
                Told::Hit(h) => Val::num(h.map_or(0.0, |h| h.strength)),
            });
        }
        let o = self.e.resolve(self.o, r)?;
        Ok(spoken(self.e.spoken(o, &r.param), self.e.get(o, &r.param, self.at)?, false))
    }
    fn later(&self, secs: f64, f: &mut dyn FnMut(&dyn Env) -> Rv) -> Rv {
        let by = Time::from_secs(secs);
        // the time of a composition runs at its own speed
        let speed = self.e.user.filter(|_| self.at.ct.is_some()).map_or(1.0, |u| u.speed);
        let at = match (self.at.ct, self.o) {
            // asked in its own time
            (Some((c, t)), Owner::Comp(id, _)) if c == id => At { tl: if speed.abs() < 1e-9 { self.at.tl } else { self.at.tl + by.mul_f64(1.0 / speed) }, ct: Some((c, t + by)) },
            (Some((c, t)), _) => At { tl: self.at.tl + by, ct: Some((c, t + by.mul_f64(speed))) },
            (None, _) => At { tl: self.at.tl + by, ct: None },
        };
        // (the own value of another moment is looked up anew)
        let (e, o, id) = (self.e, self.o, self.id);
        let own = || e.own(o, id, at).unwrap_or(Val::num(0.0));
        f(&Scope { e, o, id, at, own: &own })
    }
    fn ask(&self, r: &Ref, a: Ask) -> std::result::Result<Told, String> {
        self.signal(r, Some(a))
    }
    fn step(&self) -> std::result::Result<(), String> {
        let e = self.e;
        match e.work.get() {
            0 => return Err(format!("it takes more than {MAX_WORK} operations")),
            n => e.work.set(n - 1),
        }
        if e.inside.get() >= MAX_INSIDE {
            return Err(format!("it is made of more than {MAX_INSIDE} others in each other"));
        }
        e.inside.set(e.inside.get() + 1);
        Ok(())
    }
    fn done(&self) {
        self.e.inside.set(self.e.inside.get().saturating_sub(1))
    }
}
impl Scope<'_, '_> {
    /// What is heard or played now.
    fn signal(&self, r: &Ref, a: Option<Ask>) -> std::result::Result<Told, String> {
        let (p, s, t) = (self.e.p, self.e.seq, self.at.tl);
        let of = match r.who {
            Who::Score(id) => {
                let s = p.scores.iter().find(|s| s.id == id).ok_or_else(|| format!("@midi:{id} is not there (any more)"))?;
                return match a {
                    Some(a) => s.ask(t, a),
                    None => s.word(t, &r.param).map(Told::Number),
                };
            }
            Who::Track(id) => heard::Source::Track(id),
            Who::Timeline => heard::Source::Timeline,
            Who::Clip(c) => heard::Source::Clip(c),
            _ => heard::Source::Clip(self.e.home(self.o).ok_or("it is not in a clip here")?.id),
        };
        let has = |s: &Sequence| match of {
            heard::Source::Clip(c) => s.clip(c).is_some(),
            heard::Source::Track(t) => s.audio.iter().any(|x| x.id == t),
            heard::Source::Timeline => true,
        };
        let (s, t) = self.e.reach(&has, t).unwrap_or((s, t));
        match a {
            Some(a) => heard::ask(p, s, of, t, a),
            None if HEARD.contains(&&*r.param) => heard::word(p, s, of, t, &r.param).map(Told::Number),
            None => Err(format!("{} alone is no value", r.who.address())),
        }
    }
}
/// Timelines in each other that are gone up through.
const MAX_TIMELINES: usize = 8;
/// The clips that show a timeline, by the timelines that they lie in.
fn shown_in(p: &Project, seq: Id) -> Vec<(&Sequence, &Clip)> {
    let of = |s| Sequence::tracks(s).filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips).filter(move |c| c.is_nested() && c.sequence == seq);
    p.sequences.values().filter(|s| s.id != seq).flat_map(|s| of(&**s).map(move |c| (&**s, &**c))).collect()
}
/// When a clip shows a moment of its source.
fn moment(c: &Clip, t: Time) -> Time {
    if c.freeze || c.speed.abs() < 1e-9 {
        return c.start;
    }
    if c.remap.len() > 1 {
        return c.moments(t).first().copied().unwrap_or(c.start);
    }
    if c.reverse { c.end() - (t + Time(1) - c.src_in).mul_f64(1.0 / c.speed) } else { c.start + (t - c.src_in).mul_f64(1.0 / c.speed) }
}
/// A clip as it is drawn at `tl`, with values instead of links, and what went wrong. None: nothing is linked.
pub fn resolved(p: &Project, seq: &Sequence, c: &Clip, tl: Time) -> Option<(Clip, Vec<String>)> {
    if !linked(c) {
        return None;
    }
    let user = User { clip: c, fx: None, comp: if c.kind == ClipKind::Comp { c.comp } else { 0 }, tl, ct: Time::ZERO, speed: 0.0 };
    let e = Eval::of_comp(p, seq, user);
    let frame = seq.rate.frame_dur();
    let mut out = c.clone();
    if let Some(v) = e.plain(Owner::Clip(c.id), &c.video, schemas::clip_video(), tl, frame) {
        out.video = v
    }
    if let Some(v) = own_schema(p, c).and_then(|s| e.plain(Owner::Own(c.id), &c.gen_params, s, tl, frame)) {
        out.gen_params = v
    }
    for (f, o) in c.fx.iter().zip(&mut out.fx) {
        if let Some(v) = fx_schema(p, f).and_then(|s| e.plain(Owner::Fx(f.id), &f.params, s, tl, frame)) {
            o.params = v
        }
    }
    if let Some(g) = c.grade.as_ref().filter(|g| g.nodes.iter().any(|n| n.params.has_links())) {
        let mut g = Grade::clone(g);
        for n in &mut g.nodes {
            if let Some(v) = e.plain(Owner::Node(c.id, n.id), &n.params, n.schema(), tl, frame) {
                n.params = v
            }
        }
        out.grade = Some(Arc::new(g))
    }
    Some((out, e.problems()))
}

// ------------------------------------------------------------------ the graph of references
/// What the text of a timeline has where an expression makes a parameter of it (a timeline that is not read: `timelines`).
pub(crate) const IN_TEXT: [&str; 1] = ["\"link\": \""];
/// Whether something goes on from a composition: it has links of its own, or parameters that follow those of whoever uses it. Only so a way leads from one
/// timeline into another.
pub(crate) fn passed_on(p: &Project) -> bool {
    fn one(c: &Comp) -> bool {
        !c.published.is_empty() || c.nodes.iter().any(|n| n.params.has_links() || n.inner.as_ref().is_some_and(|g| one(g)))
    }
    p.comps.values().any(|c| one(c))
}
/// The timelines that a circle may go through. One that is not read is as its file has it, where it was in none by itself, and nothing of it has changed: a way
/// leads into it only through a composition that something goes on from, or from an expression that names a thing of it; and on from it only if it has an
/// expression itself. Those are read for it, no others.
pub(crate) fn in_ways(p: &Project) -> Vec<&SequenceRef> {
    // (while a file is opened, and where who asks has read them before: what is not read is left as it is)
    if crate::timelines::is_opening() {
        return p.sequences.loaded().map(|x| x.1).collect();
    }
    if passed_on(p) {
        return p.sequences.having(&IN_TEXT).collect();
    }
    let mut of: Vec<&SequenceRef> = p.sequences.loaded().map(|x| x.1).collect();
    let mut i = 0;
    while let Some(s) = of.get(i).copied() {
        i += 1;
        let mut names: Vec<Id> = vec![];
        let mut put = |s: &ParamSet| {
            names.extend(s.links().flat_map(|l| l.1.refs()).filter_map(|r| match r.who {
                Who::Clip(i) | Who::Fx(i) | Who::Title(i) | Who::Generator(i) | Who::Node(i, _) => Some(i),
                _ => None,
            }))
        };
        for c in s.video.iter().chain(&s.subs).flat_map(|t| &t.clips).filter(|c| linked(c)) {
            put(&c.video);
            put(&c.gen_params);
            c.fx.iter().for_each(|f| put(&f.params));
            c.grade.iter().flat_map(|g| &g.nodes).for_each(|n| put(&n.params));
        }
        // (what it names of its own is here)
        names.retain(|n| s.clip(*n).is_none());
        if !names.is_empty() {
            let more: Vec<&SequenceRef> = p.sequences.unread_with(&IN_TEXT, &names).into_iter().filter(|m| !of.iter().any(|o| o.id == m.id)).collect();
            of.extend(more)
        }
    }
    of
}
/// Every link of the project: (where, whose, parameter, expression). Where: the timeline, 0 for compositions.
pub fn all(p: &Project) -> Vec<(Id, Owner, Arc<str>, Arc<Expr>)> {
    all_of(p, p.sequences.having(&IN_TEXT))
}
fn all_of<'a>(p: &Project, of: impl Iterator<Item = &'a SequenceRef>) -> Vec<(Id, Owner, Arc<str>, Arc<Expr>)> {
    let mut out = vec![];
    fn put(out: &mut Vec<(Id, Owner, Arc<str>, Arc<Expr>)>, seq: Id, o: Owner, s: &ParamSet) {
        out.extend(s.links().map(|(id, e)| (seq, o, id.clone(), e.clone())))
    }
    for s in of {
        for c in s.video.iter().chain(&s.subs).flat_map(|t| &t.clips).filter(|c| linked(c)) {
            put(&mut out, s.id, Owner::Clip(c.id), &c.video);
            put(&mut out, s.id, Owner::Own(c.id), &c.gen_params);
            c.fx.iter().for_each(|f| put(&mut out, s.id, Owner::Fx(f.id), &f.params));
            c.grade.iter().flat_map(|g| &g.nodes).for_each(|n| put(&mut out, s.id, Owner::Node(c.id, n.id), &n.params));
        }
    }
    for (id, g) in p.comps.iter().filter(|g| comp_linked(g.1)) {
        g.visit(&mut |n| put(&mut out, 0, Owner::Comp(*id, n.id), &n.params));
    }
    out
}
fn any(p: &Project, of: &[&SequenceRef]) -> bool {
    of.iter().any(|s| s.video.iter().chain(&s.subs).flat_map(|t| &t.clips).any(|c| linked(c))) || p.comps.values().any(|g| comp_linked(g))
}
type Slot = (Owner, Arc<str>);
/// Links that depend on themselves, in words.
pub fn circles(p: &Project) -> Vec<String> {
    let name = |s: &Slot| format!("{}.{}", s.0.address(), s.1);
    let say = |way: &[Slot]| format!("links go in a circle: {} → {}", way.iter().map(name).collect::<Vec<_>>().join(" → "), name(&way[0]));
    ways(p).iter().map(|w| say(w)).collect()
}
/// The circles, each once by the links of its way (as many as fit into some memory: there may be any number).
fn ways(p: &Project) -> Vec<Vec<Slot>> {
    let of = in_ways(p);
    if !any(p, &of) {
        return vec![];
    }
    let mut users: HashMap<Id, Vec<(&ClipRef, Id)>> = HashMap::new();
    let mut homes: HashMap<(Id, Id), Vec<Id>> = HashMap::new();
    for s in &of {
        let sid = &s.id;
        for c in s.video.iter().flat_map(|t| &t.clips) {
            c.fx.iter().for_each(|f| homes.entry((*sid, f.id)).or_default().push(c.id));
            let own = (c.kind == ClipKind::Comp).then_some(c.comp);
            let mut v: Vec<Id> = own.into_iter().chain(c.fx.iter().map(|f| f.comp).filter(|i| *i != 0)).chain(c.transition_comps()).collect();
            v.sort_unstable();
            v.dedup();
            v.into_iter().for_each(|k| users.entry(k).or_default().push((c, *sid)));
        }
    }
    let users = |id: Id| users.get(&id).map_or(&[][..], |v| v);
    let mut edges: HashMap<Slot, Vec<Slot>> = HashMap::new();
    let home = |seq: Id, o: Owner| -> Vec<Id> {
        match o {
            Owner::Clip(c) | Owner::Own(c) | Owner::Node(c, _) => vec![c],
            Owner::Fx(f) => homes.get(&(seq, f)).cloned().unwrap_or_default(),
            Owner::Comp(c, _) => users(c).iter().map(|u| u.0.id).collect(),
        }
    };
    for (seq, o, id, e) in all_of(p, of.iter().copied()) {
        let clips = home(seq, o);
        let to = edges.entry((o, id)).or_default();
        for r in e.refs().iter().filter(|r| !r.is_signal()) {
            let mut add = |c: Option<Id>| to.extend(absolute(o, r, &|| c).ok().map(|x| (x, r.param.clone())));
            if clips.is_empty() { add(None) } else { clips.iter().for_each(|c| add(Some(*c))) }
        }
    }
    // a parameter inside of a composition follows the published one of its users
    for (id, c) in &p.comps {
        let users: Vec<Owner> = users(*id)
            .iter()
            .flat_map(|(k, _)| {
                let own = (k.kind == ClipKind::Comp && k.comp == *id).then_some(Owner::Own(k.id));
                own.into_iter().chain(k.fx.iter().filter(|f| f.comp == *id).map(|f| Owner::Fx(f.id))).collect::<Vec<_>>()
            })
            .collect();
        fn groups(id: Id, g: &Comp, users: &[Owner], edges: &mut HashMap<Slot, Vec<Slot>>) {
            for x in &g.published {
                let to = edges.entry((Owner::Comp(id, x.node), x.param.as_str().into())).or_default();
                to.extend(users.iter().map(|u| (*u, Arc::<str>::from(x.id.as_str()))));
            }
            for n in &g.nodes {
                if let Some(i) = &n.inner {
                    groups(id, i, &[Owner::Comp(id, n.id)], edges)
                }
            }
        }
        groups(*id, c, &users, &mut edges);
    }
    // depth first, without recursion
    let mut state: HashMap<&Slot, u8> = HashMap::new();
    let (mut out, mut room): (Vec<Vec<Slot>>, usize) = (vec![], 1 << 20);
    let mut roots: Vec<&Slot> = edges.keys().collect();
    roots.sort_by_key(|s| (s.0.address(), s.1.clone()));
    for root in roots {
        let mut stack: Vec<(&Slot, usize)> = vec![(root, 0)];
        while let Some((s, i)) = stack.pop() {
            if i == 0 {
                match state.get(s) {
                    Some(2) => continue,
                    Some(_) => continue,
                    None => {
                        state.insert(s, 1);
                    }
                }
            }
            match edges.get(s).and_then(|e| e.get(i)) {
                None => {
                    state.insert(s, 2);
                }
                Some(next) => {
                    stack.push((s, i + 1));
                    match state.get(next) {
                        Some(1) => {
                            let from = stack.iter().position(|x| x.0 == next).unwrap_or(0);
                            let way: Vec<Slot> = stack[from..].iter().map(|x| x.0.clone()).collect();
                            room = room.saturating_sub(way.len());
                            out.push(way);
                            if room == 0 {
                                return out;
                            }
                        }
                        Some(_) => {}
                        None => stack.push((next, 0)),
                    }
                }
            }
        }
    }
    out
}
/// Removes links until there is no circle: whose parameter lost its link, and the circle in words.
pub(crate) fn break_circles(p: &mut Project) -> Vec<(Owner, Arc<str>, String)> {
    let mut out = vec![];
    loop {
        let ways = ways(p);
        if ways.is_empty() {
            return out;
        }
        // the last link of a circle that is one; a link that is gone has opened the other circles it was in
        let links: HashMap<Slot, (usize, Id)> = all(p).into_iter().enumerate().map(|(i, (seq, o, id, _))| ((o, id), (i, seq))).collect();
        let mut gone: HashSet<Slot> = HashSet::new();
        let before = out.len();
        for way in ways {
            if way.iter().any(|s| gone.contains(s)) {
                continue;
            }
            let Some((s, seq)) = way.iter().filter_map(|s| links.get(s).map(|l| (l.0, s, l.1))).max_by_key(|x| x.0).map(|x| (x.1, x.2)) else { continue };
            if unlink(p, seq, s.0, &s.1) {
                let name = |s: &Slot| format!("{}.{}", s.0.address(), s.1);
                let round: Vec<String> = way.iter().take(8).map(name).collect();
                let more = if way.len() > 8 { " → …" } else { "" };
                out.push((s.0, s.1.clone(), format!("links go in a circle: {}{more} → {}", round.join(" → "), name(&way[0]))));
                gone.insert(s.clone());
            }
        }
        if out.len() == before {
            return out;
        }
    }
}
/// Clips that values of this one follow.
pub(crate) fn followed(c: &Clip) -> Vec<Id> {
    if !linked(c) {
        return vec![];
    }
    let v = std::cell::RefCell::new(vec![]);
    let f = |e: &Expr| {
        e.mapped(&|w: Who| {
            if let Who::Clip(x) | Who::Title(x) | Who::Generator(x) | Who::Node(x, _) = w {
                v.borrow_mut().push(x)
            }
            w
        })
    };
    let each = |p: &ParamSet| p.links().for_each(|(_, e)| drop(f(e)));
    each(&c.video);
    each(&c.gen_params);
    c.fx.iter().for_each(|x| each(&x.params));
    c.grade.iter().flat_map(|g| &g.nodes).for_each(|n| each(&n.params));
    v.into_inner()
}
/// A clip was copied as `c`: what its links say about the original and its parts now means the copy.
pub(crate) fn follow_copy(old: &Clip, c: &mut Clip) {
    follow_copies(vec![(old, c)])
}
/// Clips that were copied together (a timeline, a selection): what their links say about each other now means the copies. What was copied more
/// than once means its first copy.
pub fn follow_copies(mut pairs: Vec<(&Clip, &mut Clip)>) {
    crate::edit::gapless::follow_copies(&mut pairs);
    over_copies(&mut pairs);
    if !pairs.iter().any(|(_, c)| linked(c)) {
        return;
    }
    let (mut clips, mut fx, mut nodes) = (HashMap::new(), HashMap::new(), HashMap::new());
    for (old, c) in &pairs {
        clips.entry(old.id).or_insert(c.id);
        for (a, b) in old.fx.iter().zip(&c.fx) {
            fx.entry(a.id).or_insert(b.id);
        }
        for (a, b) in old.grade.iter().zip(&c.grade).flat_map(|(a, b)| a.nodes.iter().zip(&b.nodes)) {
            nodes.entry((old.id, a.id)).or_insert(b.id);
        }
    }
    let of = |x: Id| clips.get(&x).copied();
    let to = |w: Who| match w {
        Who::Clip(x) => Who::Clip(of(x).unwrap_or(x)),
        Who::Title(x) => Who::Title(of(x).unwrap_or(x)),
        Who::Generator(x) => Who::Generator(of(x).unwrap_or(x)),
        Who::Fx(f) => Who::Fx(fx.get(&f).copied().unwrap_or(f)),
        Who::Node(x, n) => match of(x) {
            Some(c) => Who::Node(c, nodes.get(&(x, n)).copied().unwrap_or(n)),
            None => w,
        },
        w => w,
    };
    let f = |e: &Expr| e.mapped(&to);
    for (_, c) in &mut pairs {
        c.video.map_links(&f);
        c.gen_params.map_links(&f);
        c.fx.iter_mut().for_each(|x| x.params.map_links(&f));
        if let Some(g) = c.grade.as_mut().filter(|g| g.nodes.iter().any(|n| n.params.has_links())) {
            Arc::make_mut(g).nodes.iter_mut().for_each(|n| n.params.map_links(&f))
        }
    }
}
/// Titles that were made over clips, and were copied with them: each is over the copy.
fn over_copies(pairs: &mut [(&Clip, &mut Clip)]) {
    if !pairs.iter().any(|(_, c)| over_one(c)) {
        return;
    }
    let mut now = HashMap::new();
    pairs.iter().for_each(|(old, c)| drop(now.entry(old.id).or_insert(c.id)));
    for d in pairs.iter_mut().filter_map(|(_, c)| c.data.as_mut()) {
        if let Some(to) = now.get(&d.over) {
            Arc::make_mut(d).over = *to
        }
    }
}
fn over_one(c: &Clip) -> bool {
    c.data.as_ref().is_some_and(|d| d.over != 0)
}
/// Its tracks have new numbers: what listens to one listens to the same.
pub(crate) fn follow_tracks(s: &mut Sequence, now: &HashMap<Id, Id>) {
    let to = |w: Who| match w {
        Who::Track(t) => Who::Track(now.get(&t).copied().unwrap_or(t)),
        w => w,
    };
    for t in s.tracks_mut().filter(|t| t.clips.iter().any(|c| linked(c))) {
        for c in Arc::make_mut(t).clips.iter_mut().filter(|c| linked(c)) {
            let c = Arc::make_mut(c);
            let f = |e: &Expr| if e.refs().iter().any(|r| matches!(r.who, Who::Track(_))) { e.mapped(&to) } else { e.clone() };
            let grade = c.grade.as_mut().filter(|g| g.nodes.iter().any(|n| n.params.has_links())).map(Arc::make_mut);
            let nodes = grade.into_iter().flat_map(|g| &mut g.nodes).map(|n| &mut n.params);
            [&mut c.video, &mut c.gen_params].into_iter().chain(c.fx.iter_mut().map(|f| &mut f.params)).chain(nodes).for_each(|p| p.map_links(&f))
        }
    }
}
/// The same for a whole timeline that was copied; `before`: its clips as they were, in the order of `tracks`.
pub(crate) fn follow_timeline(before: &[ClipRef], s: &mut Sequence) {
    if !before.iter().any(|c| linked(c) || c.connected.to != 0 || over_one(c)) {
        return;
    }
    let clips = s.tracks_mut().flat_map(|t| &mut Arc::make_mut(t).clips).map(Arc::make_mut);
    follow_copies(before.iter().map(|c| &**c).zip(clips).collect())
}
/// Whether the parameters of a table can be linked: those that pictures are made of.
pub fn linkable(s: &ParamSchema) -> Result<()> {
    let sound = schemas::AUDIO_FX.iter().any(|x| std::ptr::eq(x, s)) || ["clip_audio", "track_audio"].contains(&s.id);
    ensure!(!sound, "{}: sound has no links: use keyframes", s.en);
    ensure!(
        !schemas::all_transitions().any(|x| std::ptr::eq(x, s)),
        "{}: transitions have no links: their progress is their animation",
        s.en
    );
    ensure!(!["job", "window"].contains(&s.id), "{}: its parameters have no links", s.en);
    Ok(())
}
/// Takes the link off a parameter.
pub fn unlink(p: &mut Project, seq: Id, o: Owner, id: &str) -> bool {
    if let Owner::Comp(c, n) = o {
        return p.comp_mut(c).ok().and_then(|c| c.find_mut(n)).is_some_and(|n| n.params.unlink(id));
    }
    let clip = match o {
        Owner::Clip(c) | Owner::Own(c) | Owner::Node(c, _) => Some(c),
        _ => p.seq(seq).and_then(|s| {
            s.tracks().flat_map(|t| &t.clips).find(|c| matches!(o, Owner::Fx(f) if c.fx.iter().any(|x| x.id == f))).map(|c| c.id)
        }),
    };
    let Some(c) = clip.and_then(|c| p.clip_mut(seq, c).ok()) else { return false };
    match o {
        Owner::Clip(_) => c.video.unlink(id),
        Owner::Own(_) => c.gen_params.unlink(id),
        Owner::Fx(f) => c.fx.iter_mut().find(|x| x.id == f).is_some_and(|x| x.params.unlink(id)),
        Owner::Node(_, n) => c.grade.as_mut().and_then(|g| Arc::make_mut(g).node_mut(n)).is_some_and(|n| n.params.unlink(id)),
        Owner::Comp(..) => false,
    }
}
