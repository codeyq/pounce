//! Grade windows stand in the frame, not on the picture: when their clip is moved, zoomed, reframed, fitted or stabilised, or the frame gets
//! another shape, they stay where they were (a tracked mosaic no longer covers its face). Until they follow, every such edit says so, with the
//! names of the windows.
use pn_model::*;
use std::sync::Arc;

/// Parameters that move a clip's picture in the frame.
pub(crate) const MOVES: &[&str] = &["position", "zoom", "rotation", "orient", "anchor", "pitch", "yaw", "flip_h", "flip_v", "distort", "distort_edge", "stab_strength", "stab_zoom", "input_position", "input_zoom", "input_rotation", "input_pitch", "input_yaw", "input_flip_h", "input_flip_v"];

/// What may be another one of a track: how many clips lie before it as they did, and the clips that are not the same ones any more.
fn parts<'a>(old: &'a Track, new: &'a Track) -> (usize, &'a [ClipRef], &'a [ClipRef]) {
    if crate::keyed::whole() { (0, &old.clips, &new.clips) } else { pn_model::clips_apart(&old.clips, &new.clips) }
}
/// Transitions that an edit left with too little media, where there was enough before; one sentence per edge (at most eight).
pub(crate) fn held(before: &Project, after: &Project) -> Vec<String> {
    let mut out = vec![];
    // a person sees the held frame and the mark on the transition
    if pn_model::actor() == "person" {
        return out;
    }
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let Some(was) = before.sequences.get(id).filter(|w| !Arc::ptr_eq(w, s)) else { continue };
        for t in s.video.iter().chain(&s.audio) {
            let Some(old) = was.track(t.id).filter(|w| !Arc::ptr_eq(w, t)) else { continue };
            let (from, gone, new) = parts(old, t);
            // (the first one after what changed has another neighbour)
            for i in (from.max(1)..(from + new.len() + 1).min(t.clips.len())).filter(|i| t.clips[*i].head.is_some()) {
                let c = &t.clips[i];
                let k = if i < from + new.len() { gone.iter().position(|o| o.id == c.id).map(|k| from + k) } else { Some(from + gone.len()) };
                // one that is new, or that had too little already, was told where it was set
                let Some(k) = k.filter(|k| old.clips[*k].head == c.head) else { continue };
                let had = pn_model::edit::held_edges(before, was, old, k);
                if had.is_empty() {
                    out.extend(pn_model::edit::held_edges(after, s, t, i))
                }
            }
        }
    }
    out.truncate(8);
    out
}
/// Fades that a trim left no room for, where there was enough before; one sentence each (at most eight).
pub(crate) fn fades(before: &Project, after: &Project) -> Vec<String> {
    let mut out = vec![];
    // a person sees the fade
    if pn_model::actor() == "person" {
        return out;
    }
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let Some(was) = before.sequences.get(id).filter(|w| !Arc::ptr_eq(w, s)) else { continue };
        let f = |t: pn_base::Time| s.rate.to_frame_round(t);
        for t in s.tracks() {
            let Some(old) = was.track(t.id).filter(|w| !Arc::ptr_eq(w, t)) else { continue };
            let (_, was, now) = parts(old, t);
            let had: std::collections::HashMap<pn_base::Id, &pn_model::ClipRef> = was.iter().filter(|c| c.fade_in.0 > 0 || c.fade_out.0 > 0).map(|c| (c.id, c)).collect();
            for (c, o) in now.iter().filter_map(|c| Some((c, *had.get(&c.id)?))).filter(|(c, o)| c.dur < o.dur) {
                for (what, a, b, part) in [("fade-in", o.fade_in, c.fade_in_run().1, o.fade_in_part), ("fade-out", o.fade_out, c.fade_out_run().1, o.fade_out_part)] {
                    // (of one that a cut fell into the part says how much)
                    if b < a && part == Default::default() {
                        out.push(format!("the {what} of clip:{} '{}' has {} frames now, it had {}: both fades of the clip are as long as it is ({})", c.id, c.name, f(b), f(a), f(c.dur)))
                    }
                }
            }
        }
    }
    out.truncate(8);
    out
}
/// Transitions that an edit of the clips left shorter (of a cut one: a part of its clip does not go on any more), one sentence each (at most eight).
pub(crate) fn shortened(before: &Project, after: &Project) -> Vec<String> {
    let mut out = vec![];
    // a person sees the transition
    if pn_model::actor() == "person" {
        return out;
    }
    let bare = |c: &pn_model::Clip| pn_model::Clip { head: None, tail: None, ..c.clone() };
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let Some(was) = before.sequences.get(id).filter(|w| !Arc::ptr_eq(w, s)) else { continue };
        let f = |t: pn_base::Time| s.rate.to_frame_round(t);
        for t in s.video.iter().chain(&s.audio) {
            let Some(old) = was.track(t.id).filter(|w| !Arc::ptr_eq(w, t)) else { continue };
            let (_, was, now) = parts(old, t);
            let had: std::collections::HashMap<pn_base::Id, &pn_model::ClipRef> = was.iter().filter(|c| c.head.is_some() || c.tail.is_some()).map(|c| (c.id, c)).collect();
            let mut said = vec![];
            for (c, o) in now.iter().filter_map(|c| Some((c, *had.get(&c.id)?))) {
                for (edge, a, b) in [("head", &o.head, &c.head), ("tail", &o.tail, &c.tail)] {
                    if let (Some(a), Some(b)) = (a, b) {
                        if b.dur < a.dur && a.kind == b.kind {
                            said.push(format!("the {} at the {edge} of clip:{} '{}' has {} frames now, it had {}: the clips beside it have no more", b.kind, c.id, c.name, f(b.dur), f(a.dur)))
                        }
                    }
                }
            }
            // one that was asked for: nothing else of the track is another
            let asked = || now.len() == was.len() && now.iter().zip(was).all(|(a, b)| Arc::ptr_eq(a, b) || bare(a) == bare(b));
            if !said.is_empty() && !asked() {
                out.extend(said)
            }
        }
    }
    out.truncate(8);
    out
}
/// What an edit moved under windows that stayed, one sentence per clip (at most eight, then their number).
pub(crate) fn left_behind(before: &Project, after: &Project) -> Vec<String> {
    let mut out = vec![];
    let mut more = 0;
    let shape = |q: &Sequence| q.width as f64 / q.height.max(1) as f64;
    // a frame of the same shape takes the clips with it, and what their windows cover: only what is another than that was moved
    let mut sized = None;
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let larger = before.sequences.get(id).is_some_and(|w| (w.width, w.height) != (s.width, s.height) && (shape(s) / shape(w) - 1.0).abs() <= 1e-6);
        if larger {
            let p = sized.get_or_insert_with(|| before.clone());
            let _ = pn_model::edit::resize(p, *id, s.width, s.height);
        }
    }
    let before = sized.as_ref().unwrap_or(before);
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let Some(was) = before.sequences.get(id).filter(|w| !Arc::ptr_eq(w, s)) else { continue };
        let reshaped = (shape(s) / shape(was) - 1.0).abs() > 1e-6;
        // how the picture of a clip is scaled: as it says itself, else as its timeline does
        let fit = |q: &Sequence, c: &Clip| (q.scaling_of(c, pn_base::Time::ZERO), c.video.find("fit").filter(|v| v.keys.is_some()).cloned());
        let all = reshaped || s.scaling != was.scaling;
        for t in &s.video {
            if !all && was.track(t.id).is_some_and(|w| Arc::ptr_eq(w, t)) {
                continue;
            }
            // one that is the same object moved nothing
            let new = match was.track(t.id) {
                Some(old) if !all => parts(old, t).2,
                _ => &t.clips,
            };
            for c in new {
                // few clips have windows: those are looked for
                if c.grade.is_none() && c.group == 0 {
                    continue;
                }
                let now = windows(after, c);
                if now.is_empty() {
                    continue;
                }
                let Some(old) = was.clip(c.id).filter(|o| all || !Arc::ptr_eq(o, c)) else { continue };
                // windows that came with the same edit are where the caller put them, those that it moved where it put them (`edit::resize`)
                let then = windows(before, old);
                if then.is_empty() {
                    continue;
                }
                let names: Vec<String> = now.into_iter().filter(|n| then.iter().all(|o| o.0.id != n.0.id || (&o.0.params, &o.0.points) == (&n.0.params, &n.0.points))).map(|n| n.1).collect();
                if names.is_empty() {
                    continue;
                }
                let mut why: Vec<&str> = MOVES.iter().copied().filter(|k| c.video.find(k) != old.video.find(k) || c.video.is_off(k) != old.video.is_off(k)).collect();
                if fit(s, c) != fit(was, old) {
                    why.push("fit")
                }
                if c.stabilization != old.stabilization {
                    why.push("stabilisation")
                }
                if reshaped {
                    why.push("the shape of the frame")
                }
                if why.is_empty() {
                    continue;
                }
                if out.len() == 8 {
                    more += 1;
                    continue;
                }
                out.push(format!(
                    "clip:{} {} changed in {}, its grade windows stayed where they were in the frame and may not cover what they covered: {}. Look with frame_get(clip), then move them (grade_node op=window_set) or track them again (motion_track op=run)",
                    c.id,
                    c.name,
                    why.join(", "),
                    names.join(", ")
                ));
            }
        }
    }
    if more > 0 {
        out.push(format!("{more} more clips with grade windows changed in the same way"))
    }
    out
}
/// Windows that act on a clip and stand in the frame: "Face (window:5, tracked, mosaic)". Outlines, and what lies on a photo, follow the picture by themselves.
fn windows<'a>(p: &'a Project, c: &'a Clip) -> Vec<(&'a Window, String)> {
    let groups = p.groups.iter().filter(|g| c.group != 0 && g.id == c.group).flat_map(|g| g.pre.iter().chain(&g.post));
    let mut out = vec![];
    for n in c.grade.iter().chain(groups).flat_map(|g| &g.nodes).filter(|n| n.enabled) {
        for w in n.windows.iter().filter(|w| !w.disabled && w.kind != WindowType::Matte && w.on_picture == 0.0) {
            let kind = serde_json::to_value(w.kind).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
            let mut about = vec![format!("window:{}", w.id)];
            if w.params.any_animated() {
                about.push("tracked".into())
            }
            if !n.fx.is_empty() {
                about.push(n.fx.clone())
            }
            out.push((w, format!("{} ({})", if w.name.is_empty() { kind } else { w.name.clone() }, about.join(", "))))
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::*;
    /// A clip with a mosaic in a named window that is keyed, one with nothing.
    fn kit() -> (Arc<App>, Id, Id, Id) {
        let r = FrameRate::new(25, 1);
        let mut p = Project::default();
        let v = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 100, duration: Time::SECOND * 4, par: 1.0, ..Default::default() };
        let m = p.add_media(MediaItem { name: "car".into(), path: "/nowhere/car.mov".into(), offline: true, info: MediaInfo { duration: Time::SECOND * 4, video: vec![v], ..Default::default() }, ..Default::default() });
        let clip = |p: &mut Project, a: i64| Clip { id: p.new_id(), media: m, name: "car".into(), start: r.from_frame(a), dur: r.from_frame(50), stabilization: Some(Box::new(Default::default())), ..Default::default() };
        let (a, b) = (clip(&mut p, 0), clip(&mut p, 50));
        let (ia, ib) = (a.id, b.id);
        let t = Track { id: p.new_id(), clips: vec![Arc::new(a), Arc::new(b)], ..Default::default() };
        let id = p.add_sequence(Sequence { rate: r, width: 128, height: 72, video: vec![Arc::new(t)], ..Default::default() });
        p.active_sequence = id;
        let app = App::new(Engine::new());
        app.engine.doc.reset(p);
        let ok = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        ok("grade_node", json!({"op": "add", "clip": format!("clip:{ia}"), "kind": "fx", "fx": "mosaic"}));
        let n = app.project().active().unwrap().clip(ia).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        ok("grade_node", json!({"op": "window_add", "node": format!("node:{ia}/{n}"), "shape": "circle", "values": {"center": [0.3, 0.5]}}));
        let w = app.project().active().unwrap().clip(ia).unwrap().grade.as_ref().unwrap().nodes.iter().flat_map(|n| n.windows.iter()).next().unwrap().id;
        ok("grade_node", json!({"op": "window_set", "window": format!("window:{w}"), "name": "Plate"}));
        (app, ia, ib, w)
    }
    /// N2 of 
    #[test]
    fn a_moved_picture_names_its_windows() {
        let (app, a, b, w) = kit();
        let sid = app.project().active_sequence;
        let call = |tool: &str, x: Value| app.call(&Ctx::none(), tool, x.clone()).unwrap_or_else(|e| panic!("{tool} {x}: {e:#}")).json;
        let told = |o: &Value| o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|x| x.contains(&format!("clip:{a} ")) && x.contains("Plate (window:") && x.contains(&format!("window:{w}")) && x.contains("mosaic"));
        let set = |id: Id, v: Value| json!({"target": format!("clip:{id}"), "values": v});
        for v in [json!({"position": [10, 0]}), json!({"zoom": 1.5}), json!({"fit": "fill"}), json!({"rotation": 5}), json!({"stab_zoom": 1.2})] {
            let mut dry = set(a, v.clone());
            dry["dry_run"] = json!(true);
            assert!(told(&call("param_set", dry)), "rehearsed: {v}");
            let o = call("param_set", set(a, v.clone()));
            assert!(told(&o), "{v}: {o}");
            app.engine.doc.undo();
            assert!(!told(&call("param_set", set(b, v))), "a clip without windows");
            app.engine.doc.undo();
        }
        // a value that says what is so anyway moves nothing; how the timeline scales moves what does not say it itself
        assert!(!told(&call("param_set", set(a, json!({"fit": "fit"})))));
        let scale = |v: &str| call("timeline", json!({"op": "settings", "values": {"scaling": v}}));
        assert!(!told(&scale("fill")), "the clip says it itself");
        app.engine.doc.undo();
        app.engine.doc.undo();
        assert!(told(&scale("fill")));
        assert!(!told(&call("param_set", set(a, json!({"fit": "fill"})))) && told(&call("param_set", set(a, json!({"fit": "fit"})))));
        (0..3).for_each(|_| drop(app.engine.doc.undo()));
        // in a frame of another shape they follow, and nothing is said of them; those of a group that is used elsewhere stay, and are named
        let center = || app.project().active().unwrap().clip(a).unwrap().grade.as_ref().unwrap().nodes.iter().flat_map(|n| &n.windows).next().unwrap().params.value(schemas::window(), "size", Time::ZERO);
        let was = center();
        let o = call("project_settings", json!({"op": "set", "values": {"timeline_size": [72, 72]}}));
        assert!(!told(&o) && center() != was && o["followed"]["clips"] == 1, "{o}");
        app.engine.doc.undo();
        let mine = app.project();
        app.engine
            .doc
            .edit("group", "", |p| {
                let id = p.new_id();
                let g = p.active().unwrap().clip(a).unwrap().grade.clone();
                p.groups.push(GradeGroup { id, name: "g".into(), post: g, ..Default::default() });
                let s = p.active_sequence;
                let c = p.clip_mut(s, a)?;
                (c.grade, c.group) = (None, id);
                let other = pn_model::edit::new_sequence(p, "other", FrameRate::new(25, 1), 128, 72, 1, 0)?;
                let c = Clip { id: p.new_id(), kind: ClipKind::Adjustment, group: id, dur: Time::SECOND, ..Default::default() };
                Arc::make_mut(&mut p.seq_mut(other)?.video[0]).clips.push(Arc::new(c));
                Ok(())
            })
            .unwrap();
        let o = call("project_settings", json!({"op": "set", "values": {"timeline_size": [72, 72]}}));
        assert!(told(&o) && o["followed"]["left"].to_string().contains("group"), "{o}");
        app.engine.doc.undo();
        app.engine.doc.undo();
        assert!(*app.project() == *mine);
        assert!(!told(&call("project_settings", json!({"op": "set", "values": {"timeline_size": [256, 144]}}))), "the same shape, larger");
        app.engine.doc.undo();
        // one edit that does both, as a version that is brought back: what is moved beside it is said
        call("param_set", set(a, json!({"position": [10, 4]})));
        let before = app.project();
        let mut after = (*before).clone();
        pn_model::edit::resize(&mut after, sid, 256, 144).unwrap();
        assert!(after.active().unwrap().clip(a).unwrap().video != before.active().unwrap().clip(a).unwrap().video && super::left_behind(&before, &after).is_empty());
        after.clip_mut(sid, a).unwrap().video.set(schemas::clip_video(), "position", [33.0, 8.0, 0.0, 0.0], None).unwrap();
        let says = super::left_behind(&before, &after);
        assert!(says.len() == 1 && says[0].contains(&format!("clip:{a} ")) && says[0].contains("changed in position,"), "{says:?}");
        app.engine.doc.undo();
        assert!(!told(&call("timeline", json!({"op": "duplicate"}))), "a copy is the same");
        app.engine.doc.undo();
        let o = call("batch", json!({"ops": [{"tool": "param_set", "args": set(a, json!({"position": [1, 1]}))}]}));
        assert!(told(&o), "{o}");
        // what does not move the picture says nothing
        for v in [json!({"opacity": 50}), json!({"crop": [1, 1, 1, 1]})] {
            assert!(!told(&call("param_set", set(a, v.clone()))), "{v}");
        }
        call("grade_node", json!({"op": "window_set", "window": format!("window:{w}"), "enabled": false}));
        assert!(!told(&call("param_set", set(a, json!({"zoom": 2})))), "a window that is off");
        let _ = sid;
    }

    /// What is said is the same, whether only what changed is looked at or everything.
    #[test]
    fn what_is_left_behind_is_the_same() {
        use crate::keyed::tests::{kit, muddled, twice};
        let p = kit(40);
        let mut found = 0;
        for seed in 0..600 {
            let q = muddled(&p, seed);
            let (a, b) = twice(|| super::left_behind(&p, &q));
            assert_eq!(a, b, "{seed}");
            found += a.len();
        }
        assert!(found > 20, "the edits move pictures under windows: {found}");
    }
    /// `kit` with transitions and fades, and the same after some edit that nobody meant: clips go, come, change places, and have less than they had.
    fn lively(n: usize) -> Project {
        let mut p = crate::keyed::tests::kit(n);
        let r = FrameRate::new(25, 1);
        let sid = p.active_sequence;
        let s = Arc::make_mut(p.sequences.get_mut(&sid).unwrap());
        for t in s.video.iter_mut().chain(&mut s.audio) {
            let sound = t.kind == TrackKind::Audio;
            for (i, c) in Arc::make_mut(t).clips.iter_mut().enumerate() {
                let c = Arc::make_mut(c);
                if i % 3 == 1 {
                    c.head = Some(Transition { kind: if sound { "audio_fade" } else { "cross_dissolve" }.into(), dur: r.from_frame(20), ..Default::default() })
                }
                if i % 2 == 0 {
                    (c.fade_in, c.fade_out) = (r.from_frame(12), r.from_frame(8))
                }
            }
        }
        p
    }
    fn lessened(p: &Project, seed: u64) -> Project {
        let mut q = crate::keyed::tests::muddled(p, seed);
        let mut x = seed.wrapping_mul(0xD134_2543_DE82_EF95) | 1;
        let mut rnd = move |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n.max(1) as u64) as usize
        };
        let (r, sid) = (FrameRate::new(25, 1), q.active_sequence);
        let s = Arc::make_mut(q.sequences.get_mut(&sid).unwrap());
        for _ in 0..rnd(4) {
            let t = Arc::make_mut(if rnd(3) == 0 { &mut s.audio[0] } else { &mut s.video[0] });
            let k = rnd(t.clips.len());
            let c = Arc::make_mut(&mut t.clips[k]);
            match rnd(4) {
                0 => c.src_in = Time::ZERO,
                // nothing behind it: the transition into the next one has too little
                3 => c.src_in = Time::SECOND * 58,
                1 => (c.dur, c.fade_in, c.fade_out) = (r.from_frame(5), c.fade_in.min(r.from_frame(3)), c.fade_out.min(r.from_frame(2))),
                _ => c.head.iter_mut().for_each(|h| h.dur = r.from_frame(6)),
            }
        }
        q
    }
    /// The same of transitions without media, of fades without room and of transitions that became shorter.
    #[test]
    fn what_edges_lost_is_the_same() {
        use crate::keyed::tests::twice;
        let p = lively(40);
        let mut found = [0; 3];
        for seed in 0..900 {
            let q = lessened(&p, seed);
            for (n, f) in found.iter_mut().zip([super::held, super::fades, super::shortened]) {
                let (a, b) = twice(|| f(&p, &q));
                assert_eq!(a, b, "{seed}");
                *n += a.len();
            }
        }
        assert!(found.iter().all(|n| *n > 20), "{found:?}");
    }
    /// One clip of five thousand: of the others none is gone through, wherever it lies.
    #[test]
    #[cfg(debug_assertions)]
    fn one_change_is_looked_at_alone() {
        let p = lively(2_500);
        for (k, most) in [(0, 60), (1_250, 60), (2_499, 60)] {
            let mut q = p.clone();
            let sid = q.active_sequence;
            let t = Arc::make_mut(&mut Arc::make_mut(q.sequences.get_mut(&sid).unwrap()).video[0]);
            Arc::make_mut(&mut t.clips[k]).video.set_f(schemas::clip_video(), "opacity", 40.0).unwrap();
            let before = pn_model::searched();
            for f in [super::held, super::fades, super::shortened, super::left_behind] {
                f(&p, &q);
            }
            let mut r = q.clone();
            pn_model::edit::spread_nodes(&p, &mut r, true).unwrap();
            assert!(pn_model::searched() - before < most, "{k}: {}", pn_model::searched() - before);
            assert!(r == q);
        }
    }
}
