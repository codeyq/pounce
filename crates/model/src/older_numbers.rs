//! Expressions of files of 0.4.x (format 1.7 and before) said contrast and saturation of a grade node as the factor that the file keeps; since
//! G-52a they say the number that is shown (−100..700, 0 = as it is). Opened, they are written again so that they give what they gave: what an
//! expression reads of such a value is made the factor again (`(@node:7/9.saturation / 100 + 1)`), and what one gives to it is said as the
//! number (`((value / 100 + 1) * 1.5 - 1) * 100`). The modifiers behind it change that number: what they add is said a hundred times as large.
//!
//! Versions before 8 (0.4.x) read `link` in their numbers, also in a file of minor 8 (they keep its minor). So `link` keeps the expression in the
//! numbers of 0.4 (the one that came from 0.4, as long as it is not changed; else this one said back), and `now` beside it the expression of now.
//! 0.4.x drops `now` when it saves: an expression without it is in the numbers of 0.4 in a file of any minor, and is brought up on opening.
use crate::comp::Comp;
use crate::expr::{ArgKind, Expr, Ref, Who};
use crate::spoken::{Spoken, table};
use crate::*;
use pn_base::Id;
use std::collections::HashMap;
use std::sync::Arc;

/// Files from this minor version on speak the number that is shown in their expressions.
pub const ONE_NUMBER: u32 = 8;

/// Whose set a link stands in, as far as its numbers go.
#[derive(Copy, Clone)]
enum Whose {
    /// A node of a grade: its schema, and the clip it is of (where there is one).
    Node(&'static str, Option<Id>, Id),
    /// A node of a composition.
    Comp(&'static str, Id, Id),
    /// Everything else, and the clip it is of.
    Other(&'static str, Option<Id>),
}
impl Whose {
    fn schema(self) -> &'static str {
        match self {
            Whose::Node(s, ..) | Whose::Comp(s, ..) | Whose::Other(s, _) => s,
        }
    }
    fn place(self, id: &str) -> String {
        match self {
            Whose::Node(_, Some(c), n) => format!("node:{c}/{n}.{id}"),
            Whose::Node(_, None, n) => format!("node {n}.{id}"),
            Whose::Comp(_, c, n) => format!("comp:{c}/{n}.{id}"),
            Whose::Other(_, Some(c)) => format!("clip:{c}.{id}"),
            Whose::Other(..) => id.to_string(),
        }
    }
}
/// The schemas of the nodes that references can name.
#[derive(Default)]
struct Named {
    nodes: HashMap<(Id, Id), &'static str>,
    comps: HashMap<(Id, Id), &'static str>,
}
impl Named {
    fn of(p: &Project) -> Named {
        let mut n = Named::default();
        let clips = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).map(|c| &**c);
        let clips = clips.chain(p.media.values().flat_map(|m| m.original.iter().chain(&m.photo)).map(|c| &**c));
        clips.chain(p.story.variants.values().flat_map(|v| v.made.values()).map(|c| &**c)).for_each(|c| n.clip(c));
        p.comps.iter().for_each(|(id, c)| n.comp(*id, c));
        n
    }
    fn clip(&mut self, c: &Clip) {
        // (the grade that is in use first, as references read it)
        for g in c.grade.iter().chain(&c.versions) {
            for x in &g.nodes {
                self.nodes.entry((c.id, x.id)).or_insert(x.schema().id);
            }
        }
    }
    fn comp(&mut self, id: Id, c: &Comp) {
        for x in &c.nodes {
            if let Some(s) = x.schema() {
                self.comps.entry((id, x.id)).or_insert(s.id);
            }
            if let Some(g) = x.inner.as_deref() {
                self.comp(id, g)
            }
        }
    }
    /// What `other` names besides: what this one names first.
    fn and(mut self, other: Named) -> Named {
        other.nodes.into_iter().for_each(|(k, v)| drop(self.nodes.entry(k).or_insert(v)));
        other.comps.into_iter().for_each(|(k, v)| drop(self.comps.entry(k).or_insert(v)));
        self
    }
    /// How what a reference reads is spoken.
    fn said(&self, w: Whose, r: &Ref) -> Spoken {
        let schema = match (r.who, w) {
            (Who::This, w) => Some(w.schema()),
            (Who::Node(c, n), _) => self.nodes.get(&(c, n)).copied(),
            (Who::Comp(c, n), _) | (Who::OwnNode(n), Whose::Comp(_, c, _)) => self.comps.get(&(c, n)).copied(),
            _ => None,
        };
        schema.map_or(Spoken::SAME, |s| table(s, &r.param))
    }
}

/// What came of the expressions of a file.
#[derive(Default)]
struct Told {
    again: Vec<String>,
    /// Those that cannot give exactly what they gave.
    near: Vec<String>,
    /// A version before 8 saved a film of minor 8 (it drops `now`).
    saved_by_04: bool,
}

/// Called with the minor version of the file. What is said of it. (Expressions that the file said without `now` are in the numbers of 0.4, whatever
/// its minor: a version before 8 saved it.)
pub(crate) fn bring_up(p: &mut Project, minor: u32) -> Vec<String> {
    let mut any = false;
    each_set(p, &mut |_, set| any |= set.links().any(|(_, e)| e.unread()));
    if !any {
        return vec![];
    }
    let named = Named::of(p);
    let mut told = Told::default();
    every_set(p, &mut |w, set| again(set, w, &named, &mut told));
    told.saved_by_04 = minor >= ONE_NUMBER;
    said(&told)
}
/// The same for nodes that came from 0.4.x by themselves (copied there, a look that it saved) and land in `into`, on `clip` where they are of one: their
/// links. What they name of other nodes is read as `into` has those (0.4.x read them so where it copied them from the same film).
pub fn nodes_of_04<'a>(nodes: impl IntoIterator<Item = &'a mut Node>, into: &Project, clip: Option<Id>) -> Vec<String> {
    let mut nodes: Vec<&mut Node> = nodes.into_iter().collect();
    if !nodes.iter().any(|n| n.params.links().any(|(_, e)| e.unread())) {
        return vec![];
    }
    let named = Named::of(into);
    let mut told = Told::default();
    for n in nodes.iter_mut() {
        let w = Whose::Node(n.schema().id, clip, n.id);
        again(&mut n.params, w, &named, &mut told);
    }
    said(&told)
}
/// What is pasted from 0.4.x (copied there to the clipboard of the Mac) into `into`: the clips, the timelines and compositions that come with them, the
/// groups of their grades and their media. What they name of nodes that did not come along is read as `into` has those.
pub(crate) fn pasted_of_04(clips: &mut [&mut Clip], seqs: &mut [Sequence], comps: &mut [Comp], groups: &mut [GradeGroup], media: &mut [MediaItem], into: &Project) {
    let unread = |set: &ParamSet| set.links().any(|(_, e)| e.unread());
    let mut any = false;
    let mut look = |_: Whose, set: &ParamSet| any |= unread(set);
    clips.iter().for_each(|c| clip_sets(c, &mut look));
    seqs.iter().for_each(|s| seq_sets(s, &mut look));
    comps.iter().for_each(|c| comp_sets(c, c.id, true, &mut look));
    groups.iter().for_each(|g| group_sets(g, &mut look));
    media.iter().for_each(|m| media_sets(m, &mut look));
    if !any {
        return;
    }
    let mut named = Named::default();
    clips.iter().for_each(|c| named.clip(c));
    seqs.iter().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).for_each(|c| named.clip(c));
    comps.iter().for_each(|c| named.comp(c.id, c));
    let named = named.and(Named::of(into));
    let mut told = Told::default();
    let f = &mut |w: Whose, set: &mut ParamSet| again(set, w, &named, &mut told);
    clips.iter_mut().for_each(|c| clip(c, f));
    seqs.iter_mut().for_each(|s| sequence(s, f));
    comps.iter_mut().for_each(|c| comp(c, f));
    groups.iter_mut().for_each(|g| group(g, f));
    media.iter_mut().for_each(|m| media_item(m, f));
}
/// Nodes of a composition, pasted from 0.4.x or of a macro that it saved: as in their own composition, and what they name of grades as `into` has it.
pub fn comp_of_04(c: &mut Comp, into: &Project) {
    let mut any = false;
    comp_sets(c, c.id, true, &mut |_, set| any |= set.links().any(|(_, e)| e.unread()));
    if !any {
        return;
    }
    let mut named = Named::default();
    named.comp(c.id, c);
    let named = named.and(Named::of(into));
    let mut told = Told::default();
    comp(c, &mut |w: Whose, set: &mut ParamSet| again(set, w, &named, &mut told));
}
fn said(t: &Told) -> Vec<String> {
    let list = |v: &[String]| {
        let more = if v.len() > 8 { format!(" and {} more", v.len() - 8) } else { String::new() };
        v[..v.len().min(8)].join(", ") + &more
    };
    let mut out = vec![];
    if !t.again.is_empty() && t.saved_by_04 {
        out.push(format!(
            "a version before 8 (0.4) saved this film: {} expression(s) on contrast or saturation of a node are in its numbers there, and are written in the numbers of now again: {}",
            t.again.len(),
            list(&t.again)
        ));
    } else if !t.again.is_empty() {
        out.push(format!(
            "{} expression(s) said contrast or saturation of a node as the factor of 0.4 (1 = as it is): they are written in the numbers of now (0 = as it is, -100 = none) and give what they gave: {}",
            t.again.len(),
            list(&t.again)
        ));
    }
    if !t.near.is_empty() {
        out.push(format!(
            "{} of them follow a parameter that is said in another scale than their own and may give a little otherwise than in 0.4; look at them: {}",
            t.near.len(),
            list(&t.near)
        ));
    }
    out
}
/// The expressions of a set that are in the numbers of 0.4 (`Expr::unread`), in the numbers of now: what versions before 8 read of them stays theirs.
fn again(set: &mut ParamSet, w: Whose, named: &Named, told: &mut Told) {
    if !set.links().any(|(_, e)| e.unread()) {
        return;
    }
    let mut new = vec![];
    for (id, e) in set.links().filter(|(_, e)| e.unread()) {
        let own = table(w.schema(), id);
        match spoken_again(e, own, &|r| named.said(w, r)) {
            Some((text, exact)) => {
                told.again.push(w.place(id));
                if !exact {
                    told.near.push(w.place(id))
                }
                new.push((id.to_string(), Expr::said(&text, Some(&e.text))))
            }
            // (the same in both numbers)
            None => new.push((id.to_string(), Expr::new(&e.text))),
        }
    }
    for (id, e) in new {
        set.keep_said(&id, e)
    }
}

/// An expression that a macro, a recipe or a script of 0.4.x gives to a parameter of the table `schema` (`spoken::as_of_04`), in the numbers of
/// now. Without the project, a node that it names is taken for one of a grade: what it reads of contrast and saturation of nodes is made the factor.
pub(crate) fn link_of_04(schema: &str, id: &str, text: &str) -> String {
    let said = |r: &Ref| match r.who {
        Who::This => table(schema, &r.param),
        Who::Node(..) | Who::Comp(..) | Who::OwnNode(_) => table("node", &r.param),
        _ => Spoken::SAME,
    };
    spoken_again(&Expr::new(text), table(schema, id), &said).map_or_else(|| text.to_string(), |x| x.0)
}

// ------------------------------------------------------------------ what versions before 8 read
/// How a file says an expression on the parameter `id`: `link`, what versions before 8 read, and `now`, the expression of now, where they may differ.
pub(crate) fn file_form<'a>(set: &ParamSet, id: &str, e: &'a Expr) -> (std::borrow::Cow<'a, str>, Option<&'a str>) {
    use std::borrow::Cow;
    // (one that is in the numbers of 0.4 still is said as it came)
    if e.unread() || !crate::spoken::may_differ(id, &e.text) {
        return (Cow::Borrowed(&e.text), None);
    }
    if let Some(o) = &e.older {
        return (Cow::Borrowed(o), Some(&e.text));
    }
    match back(set, id) {
        // the same in both numbers, as the project knows
        Some(None) => (Cow::Borrowed(&e.text), None),
        Some(Some(t)) => (Cow::Owned(t), Some(&e.text)),
        // (written without its project: a copy, a step, the clipboard)
        None => (Cow::Borrowed(&e.text), Some(&e.text)),
    }
}
/// The expression that a file says: with `now`, that one; without it, one that may say a number otherwise is in the numbers of 0.4 until its
/// project brings it up (`bring_up`).
pub(crate) fn read_form(id: &str, link: &str, now: Option<&str>) -> Expr {
    match now {
        Some(n) => Expr::said(n, Some(link).filter(|l| *l != n)),
        None if crate::spoken::may_differ(id, link) => Expr::said(link, Some(link)),
        None => Expr::new(link),
    }
}
/// The expressions that a project that is written says back to versions before 8, by the set and the parameter: None, the same in both numbers.
type Backs = HashMap<(usize, Arc<str>), Option<String>>;
thread_local! {
    static WRITING: std::cell::RefCell<Vec<Backs>> = const { std::cell::RefCell::new(vec![]) };
}
/// Runs `f`, which writes `p` (or a part of it, as it is in `p`): its expressions of now that came from no file of 0.4 say in `link` what they are in
/// the numbers of 0.4.
pub fn writing<T>(p: &Project, f: impl FnOnce() -> T) -> T {
    writing_in(p, p, f)
}
/// The same of `part`, which is written as a part of `whole` (what its references name is there).
pub fn writing_in<T>(whole: &Project, part: &Project, f: impl FnOnce() -> T) -> T {
    let mut a = Apart::of(whole);
    each_set(part, &mut |w, set| a.sets.push((w, set)));
    a.write(f)
}
/// What is written apart from its project, the objects themselves that are written (what is copied, a look that is saved into the library, a macro or
/// a template of a composition): its expressions say in `link` what they are in the numbers of 0.4, as the project that they come from names things, and
/// the expression of now beside it (`now`), as a file says them. Versions before 8 read `link`.
pub struct Apart<'a> {
    whole: &'a Project,
    sets: Vec<(Whose, &'a ParamSet)>,
}
impl<'a> Apart<'a> {
    pub fn of(whole: &'a Project) -> Apart<'a> {
        Apart { whole, sets: vec![] }
    }
    fn with(mut self, f: impl FnOnce(&mut dyn FnMut(Whose, &'a ParamSet))) -> Self {
        let mut sets = std::mem::take(&mut self.sets);
        f(&mut |w, set| sets.push((w, set)));
        self.sets = sets;
        self
    }
    pub fn clips(self, clips: impl IntoIterator<Item = &'a Clip>) -> Self {
        self.with(|f| clips.into_iter().for_each(|c| clip_sets(c, f)))
    }
    /// A grade, of `clip` where it is of one.
    pub fn grade(self, g: &'a Grade, clip: Option<Id>) -> Self {
        self.with(|f| grade_sets(g, clip, f))
    }
    /// Nodes of a grade, of `clip` where they are of one.
    pub fn nodes(self, nodes: &'a [Node], clip: Option<Id>) -> Self {
        self.with(|f| nodes.iter().filter(|n| n.params.has_links()).for_each(|n| f(Whose::Node(n.schema().id, clip, n.id), &n.params)))
    }
    pub fn timelines(self, seqs: impl IntoIterator<Item = &'a Sequence>) -> Self {
        self.with(|f| seqs.into_iter().for_each(|s| seq_sets(s, f)))
    }
    pub fn comps(self, comps: impl IntoIterator<Item = &'a Comp>) -> Self {
        self.with(|f| comps.into_iter().for_each(|c| comp_sets(c, c.id, true, f)))
    }
    /// Nodes of the composition `comp`.
    pub fn comp_nodes(self, comp: Id, nodes: &'a [crate::comp::CompNode]) -> Self {
        let schema = |n: &crate::comp::CompNode| n.schema().map_or("", |s| s.id);
        self.with(|f| {
            for n in nodes {
                f(Whose::Comp(schema(n), comp, n.id), &n.params);
                n.versions.iter().for_each(|v| f(Whose::Comp(schema(n), comp, n.id), &v.params));
                if let Some(g) = &n.inner {
                    comp_sets(g, comp, false, f)
                }
            }
        })
    }
    pub fn groups(self, groups: impl IntoIterator<Item = &'a GradeGroup>) -> Self {
        self.with(|f| groups.into_iter().for_each(|g| group_sets(g, f)))
    }
    pub fn media(self, media: impl IntoIterator<Item = &'a MediaItem>) -> Self {
        self.with(|f| media.into_iter().for_each(|m| media_sets(m, f)))
    }
    /// Runs `f`, which writes what was named: for a file, the library or the clipboard, which older versions read (`twin::file`).
    pub fn write<T>(self, f: impl FnOnce() -> T) -> T {
        let f = || crate::twin::file(f);
        let differ = |set: &ParamSet| set.links().any(|(id, e)| e.older.is_none() && crate::spoken::may_differ(id, &e.text));
        // (a set that is reached twice is one)
        let wanted: Vec<(Whose, &ParamSet)> = self.sets.into_iter().filter(|(_, set)| differ(set)).collect();
        if wanted.is_empty() {
            return f();
        }
        let named = Named::of(self.whole);
        let mut backs = Backs::new();
        for (w, set) in wanted {
            for (id, e) in set.links().filter(|(id, e)| e.older.is_none() && crate::spoken::may_differ(id, &e.text)) {
                backs.insert((set as *const ParamSet as usize, id.clone()), down(e, w, id, &named));
            }
        }
        struct Done;
        impl Drop for Done {
            fn drop(&mut self) {
                WRITING.with(|x| drop(x.borrow_mut().pop()))
            }
        }
        WRITING.with(|x| x.borrow_mut().push(backs));
        let _done = Done;
        f()
    }
}
/// What a set that is being written (`writing`) says to versions before 8 of its expression on `id`; None: it is not known here.
fn back(set: &ParamSet, id: &str) -> Option<Option<String>> {
    WRITING.with(|x| x.borrow().last()?.get(&(set as *const ParamSet as usize, Arc::from(id))).cloned())
}
/// An expression of now in the numbers of 0.4: the other way round.
fn down(e: &Expr, w: Whose, id: &str, named: &Named) -> Option<String> {
    let inv = |s: Spoken| if s.same() { s } else { Spoken { k: 1.0 / s.k, add: -s.add / s.k } };
    spoken_again(e, inv(table(w.schema(), id)), &|r| inv(named.said(w, r))).map(|x| x.0)
}

// ------------------------------------------------------------------ one expression
/// An expression of 0.4.x on a parameter spoken as `own`, whose references read numbers spoken as `said` tells: the same in the numbers of now,
/// and whether it gives exactly what it gave. None: it says nothing that is spoken otherwise now (or cannot be read: it is kept as it is).
pub fn spoken_again(e: &Expr, own: Spoken, said: &dyn Fn(&Ref) -> Spoken) -> Option<(String, bool)> {
    if e.error().is_some() || own.same() && e.refs().iter().all(|r| said(r).same()) {
        return None;
    }
    let stages = e.stages();
    let mut exact = true;
    let base = again_text(&stages.base, own, said, &mut exact);
    let base = if own.same() {
        base
    } else if stages.base.trim() == "value" {
        "value".to_string()
    } else if let Ok(x) = stages.base.trim().parse::<f64>() {
        number(own.show(x))
    } else if own.k < 1.0 {
        // (said back to 0.4: kept / (1 / k) + add)
        format!("(({base}) / {} + {})", number(1.0 / own.k), number(own.add))
    } else {
        // (kept − c) × k, c = −add / k: what the file keeps, said
        format!("(({base}) - {}) * {}", number(-own.add / own.k), number(own.k))
    };
    let mut text = base;
    for mut m in stages.mods {
        let d = m.def();
        let mut args = vec![];
        for (i, t) in std::mem::take(&mut m.args) {
            let p = &d.params[i];
            let t = match p.kind {
                ArgKind::Number => {
                    let t = again_text(&t, own, said, &mut exact);
                    // what is added to the number is as many steps of it
                    if p.id == "amount" && !own.same() {
                        match t.trim().parse::<f64>() {
                            Ok(x) => number(own.step_shown(x)),
                            Err(_) if own.k < 1.0 => format!("({t}) / {}", number(1.0 / own.k)),
                            Err(_) => format!("({t}) * {}", number(own.k)),
                        }
                    } else {
                        t
                    }
                }
                ArgKind::Param => {
                    // a parameter that is followed is read as it is spoken: right where it is spoken as the value is
                    let r = Expr::new(&t);
                    if r.refs().first().is_some_and(|r| said(r) != own) {
                        exact = false
                    }
                    t
                }
                _ => t,
            };
            args.push((i, t));
        }
        if !own.same() && let Some(i) = d.params.iter().position(|p| p.id == "amount").filter(|i| !args.iter().any(|a| a.0 == *i)) {
            args.push((i, number(own.step_shown(d.params[i].def))));
        }
        args.sort_by_key(|a| a.0);
        m.args = args;
        text += &format!(" | {}", m.text());
    }
    if text == *e.text {
        return None;
    }
    // (what cannot be read again is kept as it was)
    Expr::new(&text).error().is_none().then_some((text, exact))
}
/// A number as it is written.
fn number(x: f64) -> String {
    let r = (x * 1e9).round() / 1e9 + 0.0;
    format!("{r}")
}
/// A part of an expression (a value, an argument) with what it reads of numbers that are spoken otherwise made the factor again.
fn again_text(t: &str, own: Spoken, said: &dyn Fn(&Ref) -> Spoken, exact: &mut bool) -> String {
    let b = t.as_bytes();
    let kept = |x: &str, s: Spoken| match s.k < 1.0 {
        // (said back to 0.4: what is read of it now, of the factor that it is there)
        true => format!("({x} * {} - {})", number(1.0 / s.k), number(s.add / s.k)),
        false => format!("({x} / {} + {})", number(s.k), number(-s.add / s.k)),
    };
    let (mut out, mut i) = (String::new(), 0);
    while i < b.len() {
        let c = b[i];
        if c == b'"' {
            let end = t[i + 1..].find('"').map_or(b.len(), |e| i + 1 + e + 1);
            out.push_str(&t[i..end]);
            i = end;
        } else if c == b'@' {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b":/_".contains(&b[j])) {
                j += 1
            }
            if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_alphabetic() {
                j += 1;
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1
                }
            }
            let token = &t[i..j];
            let before = out.trim_end();
            // a parameter that a modifier follows is named, not read
            let source = before.ends_with("follow(") || before.ends_with("source:");
            match Expr::new(token).refs().first() {
                Some(r) if !source && !said(r).same() => out.push_str(&kept(token, said(r))),
                Some(r) => {
                    // (inside a value, a modifier works on factors)
                    if source && !said(r).same() {
                        *exact = false
                    }
                    out.push_str(token)
                }
                None => out.push_str(token),
            }
            i = j;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1
            }
            let w = &t[i..j];
            let next = t[j..].trim_start().chars().next();
            let after_dot = out.ends_with('.');
            // (no argument of a modifier is called value: one before ':' is the first branch of a choice)
            if w == "value" && !own.same() && !after_dot && next != Some('(') {
                out.push_str(&kept("value", own))
            } else {
                out.push_str(w)
            }
            i = j;
        } else if c.is_ascii_digit() {
            // a number, with its exponent
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'.' || (matches!(b[j], b'-' | b'+') && matches!(b[j - 1], b'e' | b'E'))) {
                j += 1
            }
            out.push_str(&t[i..j]);
            i = j;
        } else {
            let ch = t[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

// ------------------------------------------------------------------ where links are
/// Every set of parameters that can have links, and whose it is.
fn every_set(p: &mut Project, f: &mut dyn FnMut(Whose, &mut ParamSet)) {
    for m in p.media.values_mut() {
        if m.original.is_some() || m.photo.is_some() || !m.grades.is_empty() {
            media_item(Arc::make_mut(m), f)
        }
    }
    for c in p.comps.values_mut() {
        comp(Arc::make_mut(c), f)
    }
    for s in &mut p.stills {
        grade(&mut s.grade, None, f)
    }
    p.groups.iter_mut().for_each(|g| group(g, f));
    for s in p.sequences.values_mut() {
        sequence(Arc::make_mut(s), f)
    }
    let s = Arc::make_mut(&mut p.story);
    for v in s.variants.values_mut() {
        v.made.values_mut().for_each(|c| clip(Arc::make_mut(c), f))
    }
}
/// The same, as they are.
fn each_set<'a>(p: &'a Project, f: &mut dyn FnMut(Whose, &'a ParamSet)) {
    p.media.values().for_each(|m| media_sets(m, f));
    p.comps.values().for_each(|c| comp_sets(c, c.id, true, f));
    p.stills.iter().for_each(|s| grade_sets(&s.grade, None, f));
    p.groups.iter().for_each(|g| group_sets(g, f));
    // (a timeline that is not read is written as its file has it, while a file is written: `timelines`)
    match crate::timelines::marking() {
        true => p.sequences.loaded().for_each(|(_, s)| seq_sets(s, f)),
        false => p.sequences.values().for_each(|s| seq_sets(s, f)),
    }
    p.story.variants.values().flat_map(|v| v.made.values()).for_each(|c| clip_sets(c, f));
}
fn media_sets<'a>(m: &'a MediaItem, f: &mut dyn FnMut(Whose, &'a ParamSet)) {
    m.original.iter().chain(&m.photo).for_each(|c| clip_sets(c, f));
    m.grades.iter().for_each(|g| grade_sets(g, None, f));
}
fn group_sets<'a>(g: &'a GradeGroup, f: &mut dyn FnMut(Whose, &'a ParamSet)) {
    g.graphs().for_each(|x| grade_sets(x, None, f));
    g.fx.iter().for_each(|e| f(Whose::Other("fx", None), &e.params));
}
fn seq_sets<'a>(s: &'a Sequence, f: &mut dyn FnMut(Whose, &'a ParamSet)) {
    s.grade.iter().for_each(|g| grade_sets(g, None, f));
    s.fx.iter().for_each(|e| f(Whose::Other("fx", None), &e.params));
    for t in s.tracks() {
        t.fx.iter().for_each(|e| f(Whose::Other("fx", None), &e.params));
        t.clips.iter().for_each(|c| clip_sets(c, f));
    }
}
fn clip_sets<'a>(c: &'a Clip, f: &mut dyn FnMut(Whose, &'a ParamSet)) {
    let id = c.id;
    f(Whose::Other("clip_video", Some(id)), &c.video);
    f(Whose::Other("own", Some(id)), &c.gen_params);
    c.fx.iter().for_each(|e| f(Whose::Other("fx", Some(id)), &e.params));
    c.grade.iter().chain(&c.versions).for_each(|g| grade_sets(g, Some(id), f));
}
fn grade_sets<'a>(g: &'a Grade, clip: Option<Id>, f: &mut dyn FnMut(Whose, &'a ParamSet)) {
    g.nodes.iter().filter(|n| n.params.has_links()).for_each(|n| f(Whose::Node(n.schema().id, clip, n.id), &n.params));
}
fn comp_sets<'a>(c: &'a Comp, id: Id, top: bool, f: &mut dyn FnMut(Whose, &'a ParamSet)) {
    let schema = |n: &crate::comp::CompNode| n.schema().map_or("", |s| s.id);
    for n in &c.nodes {
        let w = Whose::Comp(schema(n), id, n.id);
        f(w, &n.params);
        n.versions.iter().filter(|_| top).for_each(|v| f(w, &v.params));
        if let Some(g) = &n.inner {
            comp_sets(g, id, false, f)
        }
    }
    for n in c.made.iter().filter(|_| top).flat_map(|m| m.iter()) {
        f(Whose::Comp(schema(n), id, n.id), &n.params)
    }
}
fn media_item(m: &mut MediaItem, f: &mut dyn FnMut(Whose, &mut ParamSet)) {
    for c in m.original.iter_mut().chain(&mut m.photo) {
        clip(Arc::make_mut(c), f)
    }
    m.grades.iter_mut().for_each(|g| grade(g, None, f));
}
fn group(g: &mut GradeGroup, f: &mut dyn FnMut(Whose, &mut ParamSet)) {
    g.graphs_mut().for_each(|x| grade(x, None, f));
    g.fx.iter_mut().for_each(|e| f(Whose::Other("fx", None), &mut e.params));
}
fn sequence(s: &mut Sequence, f: &mut dyn FnMut(Whose, &mut ParamSet)) {
    if let Some(g) = &mut s.grade {
        grade(g, None, f)
    }
    s.fx.iter_mut().for_each(|e| f(Whose::Other("fx", None), &mut e.params));
    for t in s.tracks_mut() {
        let t = Arc::make_mut(t);
        t.fx.iter_mut().for_each(|e| f(Whose::Other("fx", None), &mut e.params));
        t.clips.iter_mut().for_each(|c| clip(Arc::make_mut(c), f));
    }
}
fn clip(c: &mut Clip, f: &mut dyn FnMut(Whose, &mut ParamSet)) {
    let id = c.id;
    f(Whose::Other("clip_video", Some(id)), &mut c.video);
    f(Whose::Other("own", Some(id)), &mut c.gen_params);
    c.fx.iter_mut().for_each(|e| f(Whose::Other("fx", Some(id)), &mut e.params));
    for g in c.grade.iter_mut().chain(&mut c.versions) {
        grade(g, Some(id), f)
    }
}
fn grade(g: &mut Arc<Grade>, clip: Option<Id>, f: &mut dyn FnMut(Whose, &mut ParamSet)) {
    if !g.nodes.iter().any(|n| n.params.has_links()) {
        return;
    }
    for n in Arc::make_mut(g).nodes.iter_mut() {
        let w = Whose::Node(n.schema().id, clip, n.id);
        f(w, &mut n.params)
    }
}
fn comp(c: &mut Comp, f: &mut dyn FnMut(Whose, &mut ParamSet)) {
    let id = c.id;
    let schema = |n: &crate::comp::CompNode| n.schema().map_or("", |s| s.id);
    for n in &mut c.nodes {
        let w = Whose::Comp(schema(n), id, n.id);
        f(w, &mut n.params);
        for v in &mut n.versions {
            f(w, &mut Arc::make_mut(v).params)
        }
        if let Some(g) = &mut n.inner {
            inner(Arc::make_mut(g), id, f)
        }
    }
    for n in c.made.iter_mut().flat_map(|m| Arc::make_mut(m)) {
        let w = Whose::Comp(schema(n), id, n.id);
        f(w, &mut n.params)
    }
}
/// The graph of a group of a composition: references name the composition around it.
fn inner(c: &mut Comp, id: Id, f: &mut dyn FnMut(Whose, &mut ParamSet)) {
    let schema = |n: &crate::comp::CompNode| n.schema().map_or("", |s| s.id);
    for n in &mut c.nodes {
        let w = Whose::Comp(schema(n), id, n.id);
        f(w, &mut n.params);
        if let Some(g) = &mut n.inner {
            inner(Arc::make_mut(g), id, f)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn again(text: &str, own: Spoken, sat: bool) -> Option<(String, bool)> {
        let more = Spoken::MORE;
        spoken_again(&Expr::new(text), own, &|r: &Ref| if sat && (&*r.param == "saturation" || &*r.param == "contrast") { more } else { Spoken::SAME })
    }
    #[test]
    fn they_give_what_they_gave() {
        let m = Spoken::MORE;
        assert_eq!(again("value * 1.5", m, true), Some(("(((value / 100 + 1) * 1.5) - 1) * 100".into(), true)));
        assert_eq!(again("1.25", m, true), Some(("25".into(), true)));
        assert_eq!(again("value", m, true), None);
        assert_eq!(again("@node:7/9.saturation * 40", Spoken::SAME, true), Some(("(@node:7/9.saturation / 100 + 1) * 40".into(), true)));
        assert_eq!(again("@clip:3.opacity * 40", Spoken::SAME, true), None);
        assert_eq!(again("value | shake(0.1, 4)", m, true), Some(("value | shake(amount: 10, speed: 4)".into(), true)));
        assert_eq!(again("value | random(every: 1)", m, true), Some(("value | random(amount: 1000, every: 1)".into(), true)));
        assert_eq!(again("value | follow(@node:1/2.saturation, mix: 0.5)", m, true), Some(("value | follow(source: @node:1/2.saturation, mix: 0.5)".into(), true)));
        assert_eq!(again("value | follow(@clip:2.opacity)", m, true).map(|x| x.1), Some(false));
        assert_eq!(again("@this.contrast > 1.2 ? \"value\" : 0", Spoken::SAME, true).map(|x| x.0), Some("(@this.contrast / 100 + 1) > 1.2 ? \"value\" : 0".into()));
        assert_eq!(again("value.x + @fx:3.value", m, true).map(|x| x.0), Some("(((value / 100 + 1).x + @fx:3.value) - 1) * 100".into()));
        assert_eq!(again("time > 1 ? value : 1.2", m, true).map(|x| x.0), Some("((time > 1 ? (value / 100 + 1) : 1.2) - 1) * 100".into()));
    }
    /// What is written now is said back in the numbers of 0.4 for versions before 8 (`down`): the other way round.
    #[test]
    fn they_are_said_back() {
        let back = Spoken { k: 0.01, add: 1.0 };
        let down = |text: &str, own: Spoken| {
            spoken_again(&Expr::new(text), own, &|r: &Ref| if &*r.param == "saturation" || &*r.param == "contrast" { back } else { Spoken::SAME }).map(|x| x.0)
        };
        assert_eq!(down("value * 2", back), Some("(((value * 100 - 100) * 2) / 100 + 1)".into()));
        assert_eq!(down("25", back), Some("1.25".into()));
        assert_eq!(down("value", back), None);
        assert_eq!(down("@node:8/10.contrast + 10", Spoken::SAME), Some("(@node:8/10.contrast * 100 - 100) + 10".into()));
        assert_eq!(down("value | shake(amount: 10, speed: 4)", back), Some("value | shake(amount: 0.1, speed: 4)".into()));
        assert_eq!(down("@clip:3.opacity * 2", Spoken::SAME), None);
    }
    /// A file says `link` for versions before 8 and `now` beside it, and is read as it was written; without `now` (as 0.4.x saves it) the expression is in
    /// the numbers of 0.4 until its project brings it up.
    #[test]
    fn a_file_says_both_and_is_read_so() {
        use serde_json::json;
        let mut s = ParamSet::default();
        s.keep_said("saturation", Expr::said("(((value / 100 + 1) * 1.5) - 1) * 100", Some("value * 1.5")));
        s.keep_link("opacity", "@clip:3.opacity");
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!((&v["saturation"], &v["opacity"]), (&json!({"link": "value * 1.5", "now": "(((value / 100 + 1) * 1.5) - 1) * 100"}), &json!({"link": "@clip:3.opacity"})));
        let again: ParamSet = serde_json::from_value(v).unwrap();
        let e = again.link("saturation").unwrap();
        assert!(&*e.text == "(((value / 100 + 1) * 1.5) - 1) * 100" && e.older.as_deref() == Some("value * 1.5") && !e.unread());
        assert!(again.link("opacity").is_some_and(|e| e.older.is_none()));
        let old: ParamSet = serde_json::from_value(json!({"saturation": {"link": "value * 1.5", "v": 1.1}, "opacity": {"link": "@clip:3.opacity"}})).unwrap();
        assert!(old.link("saturation").unwrap().unread() && !old.link("opacity").unwrap().unread());
        // (written without its project, one of now says both as it is)
        let mut n = ParamSet::default();
        n.keep_link("contrast", "value * 2");
        assert_eq!(serde_json::to_value(&n).unwrap()["contrast"], json!({"link": "value * 2", "now": "value * 2"}));
    }
}
