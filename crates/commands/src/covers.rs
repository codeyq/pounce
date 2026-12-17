//! What an edit does to the covers of a clip (`privacy`): they are nodes of its grade whose windows stand in the frame, over what was looked at. Whoever edits a covered clip, by hand or by a command, has to
//! know when they lie wrong now, when the clip shows what nobody looked at, or when they are gone.
use pn_base::Id;
use pn_model::looked::{self, Unseen};
use pn_model::*;
use crate::*;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    /// The picture was moved, and its covers stayed where they were.
    Stayed,
    /// It shows more than was looked at, or something else.
    More,
    /// Covers that it had are gone.
    Gone,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Changed {
    pub seq: Id,
    pub clip: Id,
    pub name: String,
    pub what: What,
    /// Of `More`: which of its pictures nobody has looked at. (None: it was covered before that was written down.)
    pub unseen: Option<Unseen>,
}
/// Those that hide what they are there for: one that is switched off is gone.
fn covers(c: &Clip) -> Vec<&Node> {
    looked::hiding(c)
}
/// How long the transitions at both of its ends show it beyond them.
fn beyond(t: &Track, i: usize) -> (pn_base::Time, pn_base::Time) {
    let on = |h: Option<&Transition>| h.filter(|h| !h.off).map(|h| (h.dur.mul_f64(h.align as f64), h.dur)).unwrap_or_default();
    let before = t.adjacent_prev(i).map_or(pn_base::Time::ZERO, |_| on(t.clips[i].head.as_ref()).0);
    let after = t.adjacent_next(i).map_or(pn_base::Time::ZERO, |n| { let h = on(n.head.as_ref()); h.1 - h.0 });
    (before, after)
}
/// Every clip that was covered, and is there in both, whose covers do not do any more what they did. One thing of each, the worst. What a clip shows more than was looked at it knows itself
/// (`pn_model::looked`): also where something inside of it was changed, or its recording is another one.
pub fn changed(before: &Project, after: &Project) -> Vec<Changed> {
    let mut out: Vec<Changed> = vec![];
    let more = looked::since(before, after);
    let open = |c: Id| more.iter().find(|x| x.1.clip == c).map(|x| x.1.clone());
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let Some(was) = before.seq(*id) else { continue };
        // (asked at every edit: who has no covers is not looked for)
        let mut old_of: HashMap<Id, (&Track, usize)> = HashMap::new();
        for t in &was.video {
            for (i, c) in t.clips.iter().enumerate().filter(|(_, c)| looked::covered(c)) {
                old_of.entry(c.id).or_insert((t, i));
            }
        }
        if old_of.is_empty() {
            continue;
        }
        let reshaped = (s.width as u64 * was.height as u64 != was.width as u64 * s.height as u64) || s.scaling != was.scaling;
        for t in &s.video {
            for (i, c) in t.clips.iter().enumerate() {
                let Some(&(old_t, old_i)) = old_of.get(&c.id) else { continue };
                let old = &old_t.clips[old_i];
                let had = covers(old);
                if had.is_empty() {
                    continue;
                }
                let (now, then) = (beyond(t, i), beyond(old_t, old_i));
                if Arc::ptr_eq(old, c) && !reshaped && now == then {
                    continue;
                }
                let has = covers(c);
                let what = if had.iter().any(|n| !has.iter().any(|m| m.hides == n.hides)) {
                    What::Gone
                } else if open(c.id).is_some() || c.looked.is_none() && (shows_more(old, c) || now.0 > then.0 || now.1 > then.1) {
                    What::More
                } else if (moved(old, c) || reshaped) && has.iter().zip(&had).all(|(a, b)| a.windows == b.windows) {
                    What::Stayed
                } else {
                    continue;
                };
                out.push(Changed { seq: *id, clip: c.id, name: c.name.clone(), what, unseen: open(c.id).filter(|_| what == What::More) })
            }
        }
    }
    for (seq, u) in more {
        if !out.iter().any(|x| x.clip == u.clip) {
            out.push(Changed { seq, clip: u.clip, name: u.name.clone(), what: What::More, unseen: Some(u) })
        }
    }
    out
}
/// Says it in the answer to a call, at once. (That covers stayed behind is said with all other windows that did: `windows::left_behind`. Whoever covers anew or takes covers away knows that they go.)
pub(crate) fn tell(info: &mut Value, before: &Project, after: &Project) {
    const MOST: usize = 8;
    let own = TOOL.get() == "privacy";
    let l: Vec<Changed> = changed(before, after).into_iter().filter(|c| c.what == What::More || c.what == What::Gone && !own).collect();
    let mut rows = vec![];
    for c in &l {
        let Some(q) = after.seq(c.seq) else { continue };
        let at = |t: pn_base::Time| q.rate.timecode(q.rate.to_frame_round(t + q.start_tc), q.drop_frame);
        let mut o = json!({"clip": format!("clip:{}", c.clip), "timeline": format!("timeline:{}", c.seq), "what": if c.what == What::Gone { "gone" } else { "more" }});
        let kinds = c.unseen.as_ref().filter(|u| u.kinds != looked::KINDS[..1]).map_or(String::new(), |u| format!(", kinds: {}", json!(u.kinds)));
        let again = format!("privacy(op=find, clips: [\"clip:{}\"]{kinds}) and op=apply cover it again", c.clip);
        let said = match (&c.unseen, c.what) {
            (_, What::Gone) => format!("clip:{} '{}' has lost covers: who or what they hid is seen. Undo brings them back, {again}", c.clip, c.name),
            (Some(u), _) => {
                (o["frames"], o["from"], o["to"]) = (json!(u.frames), time_json(q, u.from), time_json(q, u.to));
                let was = if u.covered { "is covered" } else { "was looked at, and nothing in it was to be covered" };
                format!("clip:{} '{}' {was}, and shows {} frames now that nobody looked at ({} to {}): somebody may be seen there. {again}", c.clip, c.name, u.frames, at(u.from), at(u.to))
            }
            (None, _) => format!("clip:{} '{}' is covered, and shows pictures now that nobody looked at: somebody may be seen there. {again}", c.clip, c.name),
        };
        if rows.len() < MOST {
            crate::value::warn(said)
        }
        rows.push(o)
    }
    if rows.len() > MOST {
        crate::value::warn(format!("{} more covered clips show what nobody looked at, or have lost covers (covers_changed)", rows.len() - MOST))
    }
    if !rows.is_empty() {
        rows.truncate(60);
        info["covers_changed"] = json!(rows)
    }
}
/// (Slower, faster or backwards it shows the same pictures, and the keys of its covers go along with them.)
fn shows_more(old: &Clip, new: &Clip) -> bool {
    let of = |c: &Clip| (c.kind, c.media, c.stream, c.sequence, c.angle, c.comp, c.take);
    let (a, b) = (old.source_range(), new.source_range());
    of(old) != of(new) || b.0 < a.0 || b.1 > a.1
}
/// What is another one of what the picture is moved by: as windows that stay behind are told of (`windows::left_behind`), and what is cut off it.
fn moved(old: &Clip, new: &Clip) -> bool {
    crate::windows::MOVES.iter().copied().chain(["fit", "crop"]).any(|k| old.video.find(k) != new.video.find(k) || old.video.is_off(k) != new.video.is_off(k)) || old.stabilization != new.stabilization
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_base::*;
    /// A covered clip and one beside it that has none.
    fn film() -> Project {
        let r = FrameRate::new(25, 1);
        let mut p = Project::default();
        let cover = Node { id: 90, kind: NodeType::Fx, fx: "mosaic".into(), label: "Privacy: person:1".into(), hides: "person:1".into(), windows: vec![Window { id: 91, ..Default::default() }], ..Default::default() };
        let g = Grade { nodes: vec![cover], output: 90, ..Default::default() };
        let clip = |id: Id, at: i64, g: Option<Grade>| Arc::new(Clip { id, media: 7, name: format!("c{id}"), start: r.from_frame(at), dur: r.from_frame(50), src_in: r.from_frame(20), grade: g.map(Arc::new), ..Default::default() });
        let t = Track { id: 5, clips: vec![clip(10, 0, Some(g)), clip(11, 50, None)], ..Default::default() };
        let id = p.add_sequence(Sequence { rate: r, width: 1280, height: 720, video: vec![Arc::new(t)], ..Default::default() });
        p.active_sequence = id;
        p
    }
    #[test]
    fn what_an_edit_does_to_covers_is_told_of_the_covered_clip_alone() {
        let p = film();
        let sid = p.active_sequence;
        let told = |f: &dyn Fn(&mut Project)| { let mut q = p.clone(); f(&mut q); changed(&p, &q).into_iter().map(|c| (c.clip, c.what)).collect::<Vec<_>>() };
        let set = |q: &mut Project, id: Id, k: &str, v: [f32; 4]| q.clip_mut(sid, id).unwrap().video.set(schemas::clip_video(), k, v, None).unwrap();
        let f = |n: i64| FrameRate::new(25, 1).from_frame(n);
        assert_eq!(told(&|_| {}), []);
        for (k, v) in [("position", [10.0, 0.0, 0.0, 0.0]), ("zoom", [1.2, 1.2, 0.0, 0.0]), ("rotation", [4.0; 4]), ("crop", [40.0, 0.0, 0.0, 0.0]), ("distort", [-0.1; 4])] {
            assert_eq!(told(&|q| set(q, 10, k, v)), [(10, What::Stayed)], "{k}");
            assert_eq!(told(&|q| set(q, 11, k, v)), [], "{k} of the other one");
        }
        assert_eq!(told(&|q| set(q, 10, "opacity", [50.0; 4])), []);
        assert_eq!(told(&|q| q.clip_mut(sid, 10).unwrap().dur = f(40)), [], "shorter");
        assert_eq!(told(&|q| q.clip_mut(sid, 10).unwrap().src_in = f(30)), [(10, What::More)], "slipped");
        assert_eq!(told(&|q| q.clip_mut(sid, 10).unwrap().reverse = true), [], "the same pictures backwards");
        assert_eq!(told(&|q| q.clip_mut(sid, 10).unwrap().media = 8), [(10, What::More)]);
        assert_eq!(told(&|q| q.clip_mut(sid, 11).unwrap().head = Some(Transition { dur: f(10), ..Default::default() })), [(10, What::More)], "the next one goes over from it");
        assert_eq!(told(&|q| q.clip_mut(sid, 10).unwrap().grade = None), [(10, What::Gone)]);
        assert_eq!(told(&|q| q.seq_mut(sid).unwrap().height = 1280), [(10, What::Stayed)]);
        // moved together with its cover: whoever does both knows
        assert_eq!(told(&|q| { set(q, 10, "position", [10.0, 0.0, 0.0, 0.0]); let c = q.clip_mut(sid, 10).unwrap(); Arc::make_mut(c.grade.as_mut().unwrap()).nodes[0].windows[0].invert = true }), []);
    }
}
