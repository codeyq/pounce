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
    let mut out: Sets = vec![("master".into(), 0, &s.master), (format!("timeline:{}", s.id), 0, &s.sizing)];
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
/// `of_clip` has a key somewhere: only then can one be taken away.
fn clip_has_keys(c: &Clip) -> bool {
    let fx = |v: &[Effect]| v.iter().any(|e| e.params.any_animated());
    let grade = |g: &Arc<Grade>| g.nodes.iter().any(|n| n.params.any_animated() || n.windows.iter().any(|w| w.params.any_animated()));
    let ends = [&c.head, &c.tail].into_iter().flatten().any(|t| t.params.any_animated());
    c.video.any_animated() || c.audio.any_animated() || c.gen_params.any_animated() || fx(&c.fx) || fx(&c.afx) || ends || c.grade.as_ref().is_some_and(grade)
}
/// `of_timeline` has a key somewhere.
fn timeline_has_keys(s: &Sequence) -> bool {
    let fx = |v: &[Effect]| v.iter().any(|e| e.params.any_animated());
    let grade = |g: &Arc<Grade>| g.nodes.iter().any(|n| n.params.any_animated() || n.windows.iter().any(|w| w.params.any_animated()));
    s.master.any_animated() || s.sizing.any_animated() || fx(&s.master_fx) || s.picture_fx().any(|e| e.params.any_animated()) || s.tracks().any(|t| t.audio.any_animated() || fx(&t.afx)) || s.grade.as_ref().is_some_and(grade)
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
                Some(n) => what == What::Any && (n != k || new.2.axes(&v.id) != old.axes(&v.id)) || what == What::Times && times(n) != times(k),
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
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let Some(w) = before.seq(*id).filter(|w| !Arc::ptr_eq(w, s)) else { continue };
        // (its names are made of text, and hardly ever is there a key)
        if timeline_has_keys(w) {
            compare(&mut out, of_timeline(w), of_timeline(s), what);
        }
        let mut all: Option<HashMap<Id, &ClipRef>> = None;
        for t in s.tracks() {
            let old = w.track(t.id);
            // a track that nobody touched has the clips it had
            if !whole() && old.is_some_and(|o| Arc::ptr_eq(o, t)) {
                continue;
            }
            let olds = old.map_or(&[][..], |o| &o.clips[..]);
            let mut k = 0;
            for c in &t.clips {
                // it is nearly always where it was, or one or two further after something was put in or taken out; one that the edit made was
                // nowhere; only the others are looked for
                let near = olds.get(k..(k + 3).min(olds.len())).and_then(|l| l.iter().position(|o| o.id == c.id)).filter(|_| !whole());
                let was = match near {
                    Some(j) => {
                        k += j + 1;
                        Some(&olds[k - 1])
                    }
                    None if c.id >= before.next_id && !whole() => None,
                    None => all.get_or_insert_with(|| w.tracks().flat_map(|t| &t.clips).map(|c| (c.id, c)).collect()).get(&c.id).copied(),
                };
                // (one that has no key loses none: its names are not made)
                if let Some(o) = was.filter(|o| !Arc::ptr_eq(o, c) && (whole() || clip_has_keys(o))) {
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
    /// Keyframes of axes that go another way are not the same any more, though they are at the same times with the same values; and those of axes are keyframes that are lost.
    #[test]
    fn ways_of_axes_are_looked_at() {
        let p = kit(1);
        let s = schemas::clip_video();
        let with = |f: &dyn Fn(&mut ParamSet)| {
            let mut q = p.clone();
            let (sid, id) = (q.active_sequence, q.active().unwrap().video[0].clips[0].id);
            f(&mut q.clip_mut(sid, id).unwrap().video);
            q
        };
        let keys = |v: &mut ParamSet| {
            v.set_keys(s, "position", vec![Keyframe::vec(Time::ZERO, [1.0, 2.0, 0.0, 0.0]), Keyframe::vec(Time::SECOND, [5.0, 9.0, 0.0, 0.0])]).unwrap();
            v.separate(s, "position").unwrap()
        };
        let a = with(&keys);
        let b = with(&|v| {
            keys(v);
            v.change_keys(s, "position", |c, l| Ok(l.iter().map(|k| if c == Some(1) { k.with(pn_model::Interp::Bezier) } else { *k }).collect())).unwrap();
        });
        assert_eq!(a.active().unwrap().video[0].clips[0].video.keys("position"), b.active().unwrap().video[0].clips[0].video.keys("position"));
        let names = |x: &Project, y: &Project, w: What| lost(x, y, w).into_iter().map(|l| (l.param, l.keys)).collect::<Vec<_>>();
        assert_eq!(names(&a, &b, What::Any), [("position".to_string(), true)]);
        assert!(names(&a, &a.clone(), What::Any).is_empty() && names(&a, &b, What::Times).is_empty());
        let still = with(&|v| v.set(s, "position", [3.0, 4.0, 0.0, 0.0], None).unwrap());
        assert_eq!(names(&a, &still, What::Value), [("position".to_string(), false)]);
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
    #[cfg(debug_assertions)]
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
