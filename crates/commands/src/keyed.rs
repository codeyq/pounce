//! Keys that a command takes away with a value (V-6, run 10, U2). A command that finds its values by itself asks before it does; one whose values were
//! given says that they are gone. A person does it by hand and sees the curve.
use crate::{Args, nested};
use pn_base::*;
use pn_model::params::{Keyframe, ParamDef, ParamSet};
use pn_model::*;
use std::collections::HashMap;
use std::sync::Arc;

thread_local! {
    /// The running batch does it all the same.
    pub(crate) static FORCED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Commands that find their values by themselves.
const FOUND: &[(&str, &[&str])] = &[
    ("grade", &["auto", "match", "cdl_set", "cdl_import"]),
    ("stabilize", &["reframe"]),
    ("audio_process", &["normalize"]),
];
/// Commands that mean it: keys are what they are about, or they put one whole thing in the place of another.
const MEANT: &[(&str, &[&str])] = &[
    ("keyframe", &[]),
    ("grade", &["reset", "copy", "apply", "load", "set_curve"]),
    ("grade_node", &["paste", "copy_to", "copy", "remove"]),
    ("grade_version", &[]),
    ("still", &[]),
    ("fx", &["reset", "remove", "clear"]),
    ("edit", &["paste", "paste_attributes"]),
    ("library", &[]),
    ("project", &[]),
    ("interchange", &[]),
    ("transition", &[]),
    ("motion_track", &[]),
];
fn on(list: &[(&str, &[&str])], tool: &str, op: &str) -> bool {
    list.iter().any(|(t, ops)| *t == tool && (ops.is_empty() || ops.contains(&op)))
}
struct Lost {
    /// The object, as it is written.
    of: String,
    param: String,
    times: Vec<f64>,
    /// Other keys, or a value.
    keys: bool,
}
impl Lost {
    fn words(&self) -> String {
        let t: Vec<String> = self.times.iter().take(6).map(|t| format!("{}", (t * 1e3).round() / 1e3)).collect();
        let more = if self.times.len() > 6 { ", ..." } else { "" };
        format!("{} key{} of {} of {} (t {}{more} s)", self.times.len(), if self.times.len() == 1 { "" } else { "s" }, self.param, self.of, t.join(", "))
    }
}
/// Objects as they are written, with what they are told apart by where one has two tables.
type Sets<'a> = Vec<(String, u8, &'a ParamSet)>;
/// What counts as taken away.
#[derive(Copy, Clone, PartialEq)]
enum What {
    /// No key is left.
    Value,
    /// They are not the same any more.
    Any,
    /// They are not at the same times any more (all of them moved by one amount).
    Times,
}
fn of_grade<'a>(out: &mut Sets<'a>, owner: &str, g: &'a Grade) {
    for n in &g.nodes {
        out.push((format!("node:{owner}/{}", n.id), 0, &n.params));
        out.extend(n.windows.iter().map(|w| (format!("window:{}", w.id), 0, &w.params)));
    }
}
fn of_clip(c: &Clip) -> Sets<'_> {
    let a = format!("clip:{}", c.id);
    let mut out: Sets = vec![(a.clone(), 0, &c.video), (a, 1, &c.audio)];
    let own = match c.kind {
        ClipKind::Title => "title",
        _ => "generator",
    };
    out.push((format!("{own}:{}", c.id), 0, &c.gen_params));
    out.extend(c.fx.iter().chain(&c.afx).map(|e| (format!("fx:{}", e.id), 0, &e.params)));
    for (t, edge) in [(&c.head, "head"), (&c.tail, "tail")] {
        out.extend(t.iter().map(|t| (format!("transition:{}.{edge}", c.id), 0, &t.params)))
    }
    if let Some(g) = &c.grade {
        of_grade(&mut out, &c.id.to_string(), g)
    }
    out
}
/// What is of a timeline itself and of its tracks, without the clips.
fn of_timeline(s: &Sequence) -> Sets<'_> {
    let mut out: Sets = vec![("master".into(), 0, &s.master)];
    out.extend(s.master_fx.iter().chain(s.picture_fx()).map(|e| (format!("fx:{}", e.id), 0, &e.params)));
    for t in s.tracks() {
        out.push((format!("track:{}", s.track_label(t.id)), 0, &t.audio));
        out.extend(t.afx.iter().map(|e| (format!("fx:{}", e.id), 0, &e.params)));
    }
    if let Some(g) = &s.grade {
        of_grade(&mut out, &format!("timeline:{}", s.id), g)
    }
    out
}
fn of_group(g: &GradeGroup) -> Sets<'_> {
    let mut out = vec![];
    for g in [&g.pre, &g.post].into_iter().flatten() {
        of_grade(&mut out, "group", g)
    }
    out.extend(g.fx.iter().map(|e| (format!("fx:{}", e.id), 0, &e.params)));
    out
}
fn compare(out: &mut Vec<Lost>, before: Sets, after: Sets, what: What) {
    for (of, slot, old) in before {
        let Some(new) = after.iter().find(|x| (&x.0, x.1) == (&of, slot)) else { continue };
        for v in old.iter() {
            let Some(k) = v.keys.as_ref().filter(|k| !k.is_empty()) else { continue };
            let now = new.2.keys(&v.id).filter(|k| !k.is_empty());
            let times = |k: &[Keyframe]| k.iter().map(|k| k.t).collect::<Vec<_>>();
            let gone = match now {
                None => true,
                Some(n) => what == What::Any && n != k || what == What::Times && times(n) != times(k),
            };
            if gone {
                out.push(Lost { of: of.clone(), param: v.id.to_string(), times: k.iter().map(|k| k.t.secs()).collect(), keys: now.is_some() })
            }
        }
    }
}
#[cfg(test)]
thread_local! {
    /// Nothing is left out because it is where it was (tests: what is said is the same).
    pub(crate) static WHOLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Whether everything is looked at, for the comparison of tests.
pub(crate) fn whole() -> bool {
    #[cfg(test)]
    return WHOLE.get();
    #[cfg(not(test))]
    false
}
/// Keys that were there and were taken away.
fn lost(before: &Project, after: &Project, what: What) -> Vec<Lost> {
    let mut out = vec![];
    for (id, s) in &after.sequences {
        let Some(w) = before.seq(*id).filter(|w| !Arc::ptr_eq(w, s)) else { continue };
        compare(&mut out, of_timeline(w), of_timeline(s), what);
        let mut all: Option<HashMap<Id, &ClipRef>> = None;
        for t in s.tracks() {
            let old = w.track(t.id);
            // a track that nobody touched has the clips it had
            if !whole() && old.is_some_and(|o| Arc::ptr_eq(o, t)) {
                continue;
            }
            for (i, c) in t.clips.iter().enumerate() {
                // it is nearly always where it was; only where something was put in or taken out are the others looked for
                let was = match old.and_then(|o| o.clips.get(i)).filter(|o| o.id == c.id && !whole()) {
                    Some(o) => Some(o),
                    None => all.get_or_insert_with(|| w.tracks().flat_map(|t| &t.clips).map(|c| (c.id, c)).collect()).get(&c.id).copied(),
                };
                if let Some(o) = was.filter(|o| !Arc::ptr_eq(o, c)) {
                    compare(&mut out, of_clip(o), of_clip(c), what)
                }
            }
        }
    }
    for g in &after.groups {
        if let Some(o) = before.groups.iter().find(|o| o.id == g.id && *o != g) {
            compare(&mut out, of_group(o), of_group(g), what)
        }
    }
    out
}
/// It has to be asked for: not a person's call, and not forced.
pub(crate) fn strict(a: &Args) -> bool {
    pn_model::actor() != "person" && !nested::forced(a) && !FORCED.get()
}
/// Keys that come (`new`) onto one that is there and is not one of those that went (`gone`): refused, or said. Onto each other, where two would be one:
/// refused for everybody.
pub(crate) fn onto(param: &str, of: &str, old: &[Keyframe], gone: &[usize], new: &[Keyframe], strict: bool) -> Result<()> {
    let stays = |k: &Keyframe| old.iter().enumerate().any(|(i, o)| o.t == k.t && !gone.contains(&i) && o != k);
    let twice = |i: usize, k: &Keyframe| new[..i].iter().any(|o| o.t == k.t);
    let places = |v: Vec<&Keyframe>| v.iter().map(|k| format!("t {} s", (k.t.secs() * 1e3).round() / 1e3)).collect::<Vec<String>>();
    let one = places(new.iter().enumerate().filter(|(i, k)| twice(*i, k)).map(|x| x.1).collect());
    ensure!(one.is_empty(), "two keyframes of {param} would be in one place ({of}, {})", one.join(", "));
    let at = places(new.iter().filter(|k| stays(k)).collect());
    if at.is_empty() || pn_model::actor() == "person" {
        return Ok(());
    }
    let list = at.join(", ");
    ensure!(
        !strict,
        "{param} of {of}: a key is there already at {list}, and what is moved there would take its place: choose another time, or keyframe(op=remove) first; batch(ops=[this call], force=true) does it all the same; nothing was done"
    );
    crate::value::warn(format!("{param} of {of}: the key that was at {list} went, the moved one is in its place"));
    Ok(())
}
/// Every key changed by the same; its time and the way to the next one stay. What would leave its range is refused, with the keys (`strict`), or held at its
/// end. A key that is at that end already, as silence is, stays there.
pub(crate) fn each(d: &ParamDef, of: &str, keys: &[Keyframe], change: impl Fn(&mut [f32; 4]), strict: bool) -> Result<Vec<Keyframe>> {
    let n = d.ty.comps().max(1);
    let (mut out, mut bad) = (vec![], vec![]);
    for k in keys {
        let mut v = k.v;
        change(&mut v);
        for (x, was) in v.iter_mut().zip(&k.v).take(n) {
            if (*was <= d.min && *x < d.min) || (*was >= d.max && *x > d.max) {
                *x = *was
            }
        }
        if v.iter().take(n).any(|x| !(d.min..=d.max).contains(x)) {
            bad.push(format!("t {} s ({} to {})", (k.t.secs() * 1e3).round() / 1e3, numbers(&k.v, n), numbers(&v, n)))
        }
        out.push(Keyframe { v, ..*k })
    }
    if strict && !bad.is_empty() {
        let more = if bad.len() > 6 { ", ..." } else { "" };
        bail!("{} of {of}: {} of {} keys would leave its range, {} to {} {}: {}{more}. Change it by less, or set these keys with keyframe; batch(ops=[this call], force=true) holds them at the end of the range; nothing was done", d.id, bad.len(), keys.len(), d.min, d.max, d.unit, bad[..bad.len().min(6)].join(", "))
    }
    Ok(out)
}
fn numbers(v: &[f32; 4], n: usize) -> String {
    let one = |x: &f32| format!("{}", (*x as f64 * 1e4).round() / 1e4);
    if n == 1 { one(&v[0]) } else { format!("[{}]", v.iter().take(n).map(one).collect::<Vec<_>>().join(", ")) }
}
/// Says it, or refuses.
pub(crate) fn tell(a: &Args, force: bool, before: &Project, after: &Project) -> Result<()> {
    let tool = crate::TOOL.get();
    if pn_model::actor() == "person" || on(MEANT, tool, a.op()) {
        return Ok(());
    }
    let found = on(FOUND, tool, a.op());
    let what = match tool {
        _ if !found => What::Value,
        "audio_process" => What::Times,
        _ => What::Any,
    };
    let mut v = lost(before, after, what);
    // a value that is taken away on purpose
    let values = a.get("values").and_then(|v| v.as_object());
    v.retain(|x| !values.and_then(|o| o.get(&x.param)).is_some_and(|v| v.is_null()));
    if v.is_empty() {
        return Ok(());
    }
    let list = |n: usize| v.iter().take(n).map(Lost::words).collect::<Vec<_>>().join("; ") + &if v.len() > n { format!("; and {} more", v.len() - n) } else { String::new() };
    let by = if v.iter().all(|x| x.keys) { "other keys" } else { "a value" };
    if found && !force && !FORCED.get() {
        bail!("{} would be replaced by {by}. {}; nothing was changed", list(6), nested::anyway(a))
    }
    for x in v.iter().take(12) {
        let with = if x.keys { "other keys are in their place" } else { "it has one value now" };
        let how = if found { String::new() } else { "; {\"add\": x} or {\"mul\": x} changes every key, and one at a time with at (param_set) or keyframe".into() };
        crate::value::warn(format!("{} went: {with}{how}", x.words()))
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::*;
    /// A picture and a sound track of `n` clips each, linked two and two; every fifth clip has keys on its opacity, every fourth a window.
    pub(crate) fn kit(n: usize) -> Project {
        let r = FrameRate::new(25, 1);
        let mut p = Project::default();
        let media = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), offline: true, info: MediaInfo { duration: Time::SECOND * 60, ..Default::default() }, ..Default::default() });
        let (mut v, mut a) = (vec![], vec![]);
        for i in 0..n {
            let link = p.new_id();
            for (audio, out) in [(false, &mut v), (true, &mut a)] {
                let mut c = Clip { id: p.new_id(), media, link, start: r.from_frame(i as i64 * 50), dur: r.from_frame(50), src_in: Time::SECOND, ..Default::default() };
                if !audio && i % 5 == 0 {
                    c.video.set_keys(schemas::clip_video(), "opacity", vec![Keyframe::new(Time::ZERO, 10.0), Keyframe::new(Time::SECOND, 90.0)]).unwrap();
                }
                if !audio && i % 4 == 0 {
                    let w = Window { id: p.new_id(), ..Default::default() };
                    let mut node = Node { id: p.new_id(), ..Default::default() };
                    node.windows.push(w);
                    c.grade = Some(Arc::new(Grade { nodes: vec![node], output: 0, ..Default::default() }));
                }
                out.push(Arc::new(c));
            }
        }
        let (tv, ta) = (p.new_id(), p.new_id());
        let id = p.add_sequence(Sequence {
            rate: r,
            width: 128,
            height: 72,
            video: vec![Arc::new(Track { id: tv, clips: v, ..Default::default() })],
            audio: vec![Arc::new(Track { id: ta, kind: TrackKind::Audio, clips: a, ..Default::default() })],
            ..Default::default()
        });
        p.active_sequence = id;
        p
    }
    /// Some edit that nobody meant: clips go, come, change places, and take what is of others.
    pub(crate) fn muddled(p: &Project, seed: u64) -> Project {
        let mut q = p.clone();
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut rnd = move |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n.max(1) as u64) as usize
        };
        let sid = q.active_sequence;
        let s = Arc::make_mut(q.sequences.get_mut(&sid).unwrap());
        for _ in 0..1 + rnd(4) {
            let audio = rnd(3) == 0;
            let t = Arc::make_mut(if audio { &mut s.audio[0] } else { &mut s.video[0] });
            let (k, n) = (rnd(t.clips.len()), t.clips.len());
            match rnd(7) {
                0 if n > 2 => drop(t.clips.remove(k)),
                1 => {
                    let mut c = (*t.clips[k]).clone();
                    c.id = c.id + 1_000_000 + seed as Id;
                    c.link = 0;
                    t.clips.insert(k, Arc::new(c))
                }
                2 => t.clips.swap(k, rnd(n)),
                3 => {
                    let c = Arc::make_mut(&mut t.clips[k]);
                    c.start += Time::SECOND * 3;
                }
                4 => {
                    let c = Arc::make_mut(&mut t.clips[k]);
                    c.video.reset("opacity")
                }
                5 => {
                    let c = Arc::make_mut(&mut t.clips[k]);
                    c.video.set(schemas::clip_video(), "position", [33.0, 8.0, 0.0, 0.0], None).unwrap()
                }
                _ => {
                    let c = Arc::make_mut(&mut t.clips[k]);
                    c.speed = 2.0
                }
            }
        }
        q
    }
    pub(crate) fn twice<R>(f: impl Fn() -> R) -> (R, R) {
        let a = f();
        WHOLE.set(true);
        let b = f();
        WHOLE.set(false);
        (a, b)
    }
    /// What is said is the same, whether only what changed is looked at or everything.
    #[test]
    fn what_is_lost_is_the_same() {
        let p = kit(40);
        let mut found = 0;
        for seed in 0..600 {
            let q = muddled(&p, seed);
            for what in [What::Any, What::Value, What::Times] {
                let (a, b) = twice(|| lost(&p, &q, what).iter().map(Lost::words).collect::<Vec<_>>());
                assert_eq!(a, b, "{seed}");
                found += a.len();
            }
        }
        assert!(found > 50, "the edits take keys away: {found}");
    }
    /// One clip of five thousand: the others are not looked for, and the one that is compared is it.
    #[test]
    fn one_change_costs_one_comparison() {
        let p = kit(2_500);
        let mut q = p.clone();
        let sid = q.active_sequence;
        let t = Arc::make_mut(&mut Arc::make_mut(q.sequences.get_mut(&sid).unwrap()).video[0]);
        Arc::make_mut(&mut t.clips[2_000]).video.reset("opacity");
        let before = pn_model::searched();
        assert_eq!(lost(&p, &q, What::Any).len(), 1);
        assert!(pn_model::searched() - before < 10, "clips were searched one by one: {}", pn_model::searched() - before);
        // nor when every clip is another place on: the first one went
        let mut q = p.clone();
        Arc::make_mut(&mut Arc::make_mut(q.sequences.get_mut(&sid).unwrap()).video[0]).clips.remove(0);
        let before = pn_model::searched();
        assert!(lost(&p, &q, What::Any).is_empty());
        assert!(pn_model::searched() - before < 10, "clips were searched one by one: {}", pn_model::searched() - before);
    }
}
