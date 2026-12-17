//! What clips of several timelines share: groups (N2), and the timelines that compound and multicam clips show (F3 of round 15). Whoever changes one, or
//! puts clips into one, is told of the others: `shown_in`, as for timelines that show a changed timeline.
use crate::*;
use std::collections::{HashMap, HashSet};

/// Clips named in an answer.
const NAMED: usize = 24;

/// Clips in a group: (timeline, its name, its clips), in the order of the timelines.
pub(crate) fn users(p: &Project, g: Id) -> Vec<(Id, String, Vec<Id>)> {
    let of = |s: &Sequence| s.video.iter().flat_map(|t| &t.clips).filter(|c| c.group == g).map(|c| c.id).collect::<Vec<_>>();
    // (of timelines that are not read, those whose text names the group)
    let (a, b) = (format!("\"group\": {g},"), format!("\"group\": {g}\n"));
    p.sequences.having(&[&a, &b]).map(|s| (s.id, s.name.to_string(), of(s))).filter(|x| !x.2.is_empty()).collect()
}
pub(crate) fn users_json(u: &[(Id, String, Vec<Id>)]) -> Vec<Value> {
    u.iter().map(|(s, n, c)| json!({"timeline": format!("timeline:{s}"), "name": n, "clips": ids(c)})).collect()
}
fn ids(c: &[Id]) -> Vec<String> {
    c.iter().map(|i| format!("clip:{i}")).collect()
}
fn clips(n: usize) -> String {
    if n == 1 { "1 clip".into() } else { format!("{n} clips") }
}
/// "18 clips in 'Film' (timeline:1), 2 clips in 'Trailer' (timeline:9)"
fn places(u: &[(Id, String, Vec<Id>)]) -> String {
    let mut v: Vec<String> = u.iter().take(4).map(|(s, n, c)| format!("{} in '{n}' (timeline:{s})", clips(c.len()))).collect();
    if u.len() > 4 {
        v.push(format!("{} more timelines", u.len() - 4))
    }
    v.join(", ")
}
/// What a group does to the picture of its clips, with the values. Empty: nothing.
fn look(g: &GradeGroup) -> String {
    let sides = [("before", &g.pre), ("after", &g.post)];
    let v: Vec<String> = sides.iter().filter_map(|(n, x)| Some((n, words::set_in(x.as_deref()?))).filter(|x| !x.1.is_empty())).map(|(n, w)| format!("{n}: {}", words::short(w))).collect();
    v.join("; ")
}
fn looks(g: Option<&GradeGroup>) -> String {
    g.map(look).filter(|s| !s.is_empty()).map_or("no grade yet".into(), |s| s)
}
/// Clips that went from one group to another.
#[derive(Default)]
struct Moves(Vec<((Id, Id), Vec<Id>)>);
/// Says it in a result. Not to a person, who sees what is shown.
pub(crate) fn tell(a: &Args, info: &mut Value, before: &Project, after: &Project) {
    if before.groups.is_empty() && after.groups.is_empty() || pn_model::actor() == "person" {
        return;
    }
    let group = |p: &Project, g: Id| p.groups.iter().find(|x| x.id == g).cloned();
    let name = |g: Id| group(after, g).or(group(before, g)).map_or(format!("group:{g}"), |x| format!("group:{g} '{}'", x.name));
    let here = a.get("timeline").or(a.get("seq")).and_then(id_of).unwrap_or(after.active_sequence);
    let mut shown: Vec<Value> = vec![];
    let mut show = |u: &[(Id, String, Vec<Id>)], g: Id, why: &str| {
        for (s, n, c) in u {
            let mut o = json!({"timeline": format!("timeline:{s}"), "name": n, "group": format!("group:{g}"), "why": why, "clips": ids(&c[..c.len().min(NAMED)])});
            if c.len() > NAMED {
                o["of"] = json!(c.len())
            }
            shown.push(o)
        }
    };
    // a grade, a name
    for g in &after.groups {
        let Some(old) = before.groups.iter().find(|x| x.id == g.id && *x != g) else { continue };
        let graded = (&old.pre, &old.post) != (&g.pre, &g.post);
        let mut u = users(after, g.id);
        let several = u.len() > 1;
        u.retain(|x| x.0 != here);
        show(&u, g.id, if graded { "its group's grade was changed" } else { "its group is called otherwise now" });
        // (where only another timeline has it, that is what was meant)
        if graded && several && !u.is_empty() {
            warn(info, Some(format!("{} grades {} too: they changed as well (shown_in). grade_group(op=split, timeline=...) gives the clips of a timeline a group of their own", name(g.id), places(&u))))
        }
    }
    // membership
    let mut moves = Moves::default();
    let mut joined: Vec<(Id, Id, Vec<Id>)> = vec![];
    // (what neither has read is the same in both: `Timelines::changed`)
    for s in after.sequences.changed(&before.sequences) {
        let was = before.seq(s.id);
        if was.is_some_and(|w| Arc::ptr_eq(w, s)) {
            continue;
        }
        let old: HashMap<Id, Id> = was.into_iter().flat_map(|w| &w.video).flat_map(|t| &t.clips).map(|c| (c.id, c.group)).collect();
        for c in s.video.iter().flat_map(|t| &t.clips) {
            let from = old.get(&c.id).copied();
            match from {
                Some(f) if f == c.group => continue,
                Some(f) => match moves.0.iter_mut().find(|m| m.0 == (f, c.group)) {
                    Some(m) => m.1.push(c.id),
                    None => moves.0.push(((f, c.group), vec![c.id])),
                },
                // one that was moved here (into a compound) is in its group as before
                None if c.group == 0 || clip_of(before, c.id) => continue,
                None => {}
            }
            // what was put into it; of copies, where the timeline had none of this group before
            if c.group != 0 && group(before, c.group).is_some() && (from.is_some() || !old.values().any(|g| *g == c.group)) {
                match joined.iter_mut().find(|j| (j.0, j.1) == (s.id, c.group)) {
                    Some(j) => j.2.push(c.id),
                    None => joined.push((s.id, c.group, vec![c.id])),
                }
            }
        }
    }
    for ((f, t), c) in &moves.0 {
        let (x, y) = (group(before, *f), group(after, *t));
        let (from, to) = (looks(x.as_ref()), looks(y.as_ref()));
        // the same grade, in a group of its own, or (collapse) as its own
        if from == to || *t == 0 && a.op() == "collapse" {
            continue;
        }
        let who = match c.len() {
            1 => format!("clip:{} ", c[0]),
            n => format!("clip:{} and {} more ", c[0], n - 1),
        };
        let one = c.len() == 1;
        let (leaves, is, its) = if one { ("leaves", "is", "its look changes") } else { ("leave", "are", "their looks change") };
        let gone = if *f != 0 && group(after, *f).is_none() { ", which is gone with its grade" } else { "" };
        let mut text = who;
        if *f != 0 {
            text += &format!("{leaves} {} ({from}){gone}", name(*f))
        }
        if *t != 0 {
            text += &if *f == 0 { format!("{is} graded by {} too ({to})", name(*t)) } else { format!(" for {} ({to})", name(*t)) }
        }
        warn(info, Some(format!("{text}: {its}")))
    }
    for (s, g, c) in &joined {
        let mut u = users(after, *g);
        u.retain(|x| x.0 != *s);
        if u.is_empty() {
            continue;
        }
        show(&u, *g, "it is in the same group");
        let n = after.seq(*s).map_or(String::new(), |s| s.name.to_string());
        let all = if c.len() == 1 { format!("clip:{}", c[0]) } else { clips(c.len()) };
        warn(
            info,
            Some(format!(
                "{all} in '{n}' (timeline:{s}) {} {} with {}: a change of the group changes them all; grade_group(op=split, timeline=timeline:{s}) gives those of '{n}' a group of their own",
                if c.len() == 1 { "shares" } else { "share" },
                name(*g),
                places(&u)
            )),
        )
    }
    if !shown.is_empty() {
        let mut v = info["shown_in"].as_array().cloned().unwrap_or_default();
        v.extend(shown);
        info["shown_in"] = json!(v)
    }
}
/// What was changed in one clip that shares it is changed in all: shared nodes, then versions of a source. Each call of a batch does it, so that the next one finds
/// what this one made in every clip. Returns the clips that were given each another one, and share it no more.
pub(crate) fn spread(before: &Project, p: &mut Project) -> Result<Vec<pn_model::edit::Parted>> {
    let mut v = pn_model::edit::spread_nodes(before, p, true)?;
    v.extend(pn_model::edit::spread(before, p));
    Ok(v)
}
/// Says which clips have something of their own now that they shared, and to an agent which version a step changed in clips that it did not name.
pub(crate) fn parted(info: &mut Value, before: &Project, after: &Project, l: &[pn_model::edit::Parted]) {
    let mut told: Vec<(&str, bool)> = vec![];
    for x in l {
        if told.contains(&(&x.name, x.node)) {
            continue;
        }
        told.push((&x.name, x.node));
        let of: Vec<Id> = l.iter().filter(|y| (&y.name, y.node) == (&x.name, x.node)).map(|y| y.clip).collect();
        let who = named(&of);
        crate::value::warn(if x.node {
            format!("the shared node '{}' is a node of its own now in {who}: this step made it another one in each, and a shared node is one for all. grade_node(op=share, shared) puts the shared one in again", x.name)
        } else {
            format!("{who} have grades of their own now: this step gave each another one, and the version '{}' that they shared is one for all. It is as it was; grade_version(op=select, clips, shared) puts it in use again", x.name)
        })
    }
    if !l.is_empty() {
        info["parted"] = json!(l.iter().map(|x| json!({"clip": format!("clip:{}", x.clip), "timeline": format!("timeline:{}", x.timeline), if x.node { "node" } else { "version" }: x.name})).collect::<Vec<_>>())
    }
    if pn_model::actor() == "person" {
        return;
    }
    for (id, m) in after.media.iter().filter(|(_, m)| !m.grades.is_empty()) {
        let Some(was) = before.media.get(id).filter(|o| !Arc::ptr_eq(o, m)) else { continue };
        for g in m.grades.iter().filter(|g| was.grades.iter().any(|o| o.name == g.name && o != *g)) {
            let u: Vec<Id> = pn_model::edit::users_of_shared(after, *id, &g.name).into_iter().map(|x| x.1).collect();
            if u.len() > 1 {
                crate::value::warn(format!("the version '{}' that '{}' shares was changed, and with it every clip that uses it: {}. grade_version(op=unshare, clips) first gives a clip a grade of its own", g.name, m.name, named(&u)))
            }
        }
    }
}
/// "clip:1, clip:2 and 7 more"
fn named(c: &[Id]) -> String {
    const MOST: usize = 12;
    let mut s = c.iter().take(MOST).map(|i| format!("clip:{i}")).collect::<Vec<_>>().join(", ");
    if c.len() > MOST {
        s += &format!(" and {} more", c.len() - MOST)
    }
    s
}
/// Timelines that show a timeline: (timeline, its name, its clips).
pub(crate) fn showing(p: &Project, q: Id) -> Vec<(Id, String, Vec<Id>)> {
    // no other timeline, and nothing that could show one: no clip is asked
    if p.comps.is_empty() && p.sequences.keys().all(|s| *s == q) {
        return vec![];
    }
    pn_model::comp::showing(p, q)
}
/// A timeline without what is neither seen nor heard where it is shown.
fn shown(s: &Sequence) -> Sequence {
    let mut s = Sequence { name: String::new(), bin: 0, auto: false, off: false, position_lock: false, markers_stay: false, markers: vec![], mark_in: None, mark_out: None, start_tc: Time::ZERO, drop_frame: false, ..s.clone() };
    // what it aims at, what is said of it
    (s.comments, s.script, s.sound_in, s.sound_out, s.peak_nits, s.loudness, s.true_peak, s.came, s.dolby) = (vec![], String::new(), None, None, None, None, None, None, None);
    for t in s.tracks_mut() {
        let t = Arc::make_mut(t);
        t.position_lock = false;
        (t.name, t.label, t.locked, t.sync_lock, t.target, t.auto_select, t.height) = (String::new(), Default::default(), false, false, false, false, 0.0);
        for c in &mut t.clips {
            let c = Arc::make_mut(c);
            (c.name, c.label, c.note, c.markers, c.link, c.flags) = (String::new(), Default::default(), String::new(), vec![], 0, vec![])
        }
    }
    s
}
/// The same for the timelines inside of compound and multicam clips.
fn tell_nested(info: &mut Value, before: &Project, after: &Project) {
    // (compositions show timelines too)
    let nested = |p: &Project, s: &Sequence| s.tracks().flat_map(|t| &t.clips).flat_map(|c| pn_model::comp::timelines_of(p, c).into_iter().map(|q| (c.id, q))).collect::<Vec<_>>();
    // timeline -> those that show it
    let mut by: HashMap<Id, HashSet<Id>> = HashMap::new();
    // (of timelines that are not read, what their text says)
    for (s, shows) in pn_model::comp::shown_by_each(after) {
        shows.into_iter().for_each(|q| _ = by.entry(q).or_default().insert(s))
    }
    if by.is_empty() {
        return;
    }
    let name = |q: Id| format!("timeline:{q} '{}'", after.sequences.glance(&q).map_or(String::new(), |s| s.name));
    let told: Vec<(Value, Value)> = info["shown_in"].as_array().into_iter().flatten().map(|x| (x["timeline"].clone(), x["shows"].clone())).collect();
    let mut entries: Vec<Value> = vec![];
    let mut entry = |u: &[(Id, String, Vec<Id>)], q: Id, why: &str| {
        for (s, n, c) in u {
            let (t, shows) = (format!("timeline:{s}"), format!("timeline:{q}"));
            // black, silent or of another shape: said already
            if told.iter().any(|x| x.0 == t.as_str() && x.1 == shows.as_str()) {
                continue;
            }
            let mut o = json!({"timeline": t, "name": n, "shows": shows, "why": why, "clips": ids(&c[..c.len().min(NAMED)])});
            if c.len() > NAMED {
                o["of"] = json!(c.len())
            }
            if !entries.contains(&o) {
                entries.push(o)
            }
        }
    };
    // what is inside was changed: told where more than one timeline shows it, itself or through others
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let Some(old) = before.seq(*id).filter(|o| !Arc::ptr_eq(o, s)) else { continue };
        let (mut reach, mut i) = (vec![*id], 0);
        while let Some(q) = reach.get(i).copied() {
            i += 1;
            let mut up: Vec<Id> = by.get(&q).into_iter().flatten().copied().filter(|x| !reach.contains(x)).collect();
            up.sort_unstable();
            reach.extend(up)
        }
        if !reach.iter().any(|q| by.get(q).is_some_and(|t| t.len() > 1)) || shown(old) == shown(s) {
            continue;
        }
        let mut all: Vec<(Id, String, Vec<Id>)> = vec![];
        for q in &reach {
            let u = showing(after, *q);
            entry(&u, *q, "what it shows was changed");
            all.extend(u)
        }
        warn(info, Some(format!("{} is shown by {}: they changed as well (shown_in). compound(op=split, timeline=...) gives the clips of a timeline copies of their own", name(*id), places(&all))))
    }
    // clips that came to show what others show
    for s in after.sequences.changed(&before.sequences) {
        let was = before.seq(s.id);
        if was.is_some_and(|w| Arc::ptr_eq(w, s)) {
            continue;
        }
        let old: HashMap<Id, Id> = was.into_iter().flat_map(|w| nested(before, w)).collect();
        let mut new: Vec<(Id, Vec<Id>)> = vec![];
        for (c, q) in nested(after, s) {
            let there = before.sequences.contains_key(&q) && !old.values().any(|x| *x == q);
            // (one that was moved here shows what it showed)
            let moved = !old.contains_key(&c) && there && nested_of(before, c);
            if there && !moved {
                match new.iter_mut().find(|x| x.0 == q) {
                    Some(x) => x.1.push(c),
                    None => new.push((q, vec![c])),
                }
            }
        }
        let mut with: Vec<String> = vec![];
        for (q, c) in &new {
            let mut u = showing(after, *q);
            u.retain(|x| x.0 != s.id);
            if !u.is_empty() {
                entry(&u, *q, "it shows the same timeline");
                with.push(format!("{} as {} ({})", name(*q), places(&u), clips(c.len())))
            }
        }
        if !with.is_empty() {
            let more = if with.len() > 3 { format!(" and {} more", with.len() - 3) } else { String::new() };
            with.truncate(3);
            warn(info, Some(format!("'{}' (timeline:{}) shows the same {}{more}: what is changed inside changes them all; compound(op=split, timeline=timeline:{}) gives '{}' copies of its own", s.name, s.id, with.join(", "), s.id, s.name)))
        }
    }
    if !entries.is_empty() {
        let mut v = info["shown_in"].as_array().cloned().unwrap_or_default();
        v.extend(entries);
        info["shown_in"] = json!(v)
    }
}
impl App {
    /// The same of an edit that is made; nothing is gone through where no clip could show a timeline.
    pub(crate) fn tell_nested(&self, info: &mut Value, before: &Project, after: &Project) {
        if pn_model::actor() == "person" || after.sequences.len() < 2 {
            return;
        }
        let could = |t: &Track| t.clips.iter().any(|c| c.is_nested() || c.comp != 0 || c.fx.iter().any(|f| f.comp != 0));
        let read = self.nests.lock().of(after.sequences.loaded().flat_map(|(_, s)| s.tracks()), could).contains(&true);
        if read || after.sequences.unread_have(&["\"sequence\": ", "\"comp\": "]) {
            tell_nested(info, before, after)
        }
    }
}
/// A clip of this id shows a timeline in `p` (of timelines that are not read, those whose text has the id are read for it).
fn nested_of(p: &Project, id: Id) -> bool {
    p.sequences.having_id(id).flat_map(|s| s.tracks()).flat_map(|t| &t.clips).any(|c| c.id == id && !pn_model::comp::timelines_of(p, c).is_empty())
}
/// A clip of this id is on a track of pictures in `p`.
fn clip_of(p: &Project, id: Id) -> bool {
    p.sequences.having_id(id).flat_map(|s| &s.video).flat_map(|t| &t.clips).any(|c| c.id == id)
}
