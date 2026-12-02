//! Handles of the points of the outlines of an effect, or of the picture of a clip (its effect `mask`): they lie on the picture, wherever that lies on the
//! frame (`fx_outline` moves, enlarges and turns all of them).
use super::*;
use pn_model::vector::VPoint;

impl Controls {
    pub(super) fn fx_outlines(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, id: Id) -> bool {
        let Some(e) = find_fx(q, id).cloned().filter(|e| e.masks.iter().any(|m| !m.off)) else { return false };
        let clip = q.video.iter().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().any(|x| x.id == id)).cloned();
        let (t, shut, placed) = match &clip {
            Some(c) if shown(s, c) => {
                let p = Placed::of(&s.f.p, q, c, s.f.t);
                if p.turned {
                    return false;
                }
                // of what lies over everything: on the frame
                (c.local_time(s.f.t), locked(s, c.id), Some(p).filter(|_| c.kind != ClipKind::Adjustment))
            }
            None if q.picture_fx().any(|x| x.id == id) => (s.f.t, q.video.iter().any(|t| t.locked && t.fx.iter().any(|x| x.id == id)), None),
            _ => return false,
        };
        let size = placed.as_ref().map_or(g.map.size, |l| l.natural);
        let addr = format!("fx:{id}");
        let name = schemas::video_fx(&e.kind).map_or(String::new(), |sc| schema_name(sc).to_string());
        let why = shut.then(|| tr("viewer.locked").text);
        let look = OscLook { off: !e.enabled, locked: why, ..self.look(s, &name, &addr, true) };
        let w = schemas::window();
        let get = |k: &str| w.find(k).map(|i| e.mask_params.get(w, i, t)).unwrap_or_default();
        // where tracking has taken them: about the middle of all their points, or the one that was kept when one of them changed
        let (d, k, turned) = (get("track_pos"), get("track_scale")[0].max(1e-3), get("track_rotation")[0]);
        let mid = e.outlines_middle(t).map_or(vec2(0.0, 0.0), |m| vec2(m[0], m[1]));
        let moved = mul(mid + vec2(d[0], d[1]), size);
        let to = |p: [f32; 2]| {
            let v = moved + turn(mul(vec2(p[0], p[1]) - mid, size) * k, turned);
            placed.as_ref().map_or(v, |l| l.to_frame(v - size * 0.5))
        };
        // a point that is moved, made or taken away does not move what they are turned and enlarged about (`Effect::keep_outlines`)
        let back = |v: Vec2| {
            let layer = placed.as_ref().map_or(v, |l| l.to_layer(v) + size * 0.5);
            let p = div(turn(layer - moved, -turned) * (1.0 / k), size) + mid;
            [round(p.x, 5), round(p.y, 5)]
        };
        let mut busy = false;
        for x in e.masks.iter().filter(|x| !x.off) {
            let pts = x.at(t);
            let path: Vec<PathPoint> = pts.iter().map(|p| PathPoint { p: to(p.p), hin: to(p.h_in), hout: to(p.h_out) }).collect();
            let bezier = pts.iter().any(|p| p.h_in != p.p || p.h_out != p.p);
            let a: Arc<str> = format!("{addr}.outline{}", x.id).into();
            let key_of = |i: usize| Obj::Point(a.clone(), i as u32);
            let mut sel = std::mem::replace(&mut s.sub, Selection::with_kind(Obj::kind_key));
            let o = g.path(ui, &format!("outline.{}", x.id), &path, bezier, &mut sel, &key_of, &look);
            s.sub = sel;
            // without points the effect is the subject again
            if s.sub.is_empty() {
                s.set_sub(Obj::Fx(clip.as_ref().map_or(0, |c| c.id), id))
            }
            for act in &o.acts {
                let (new, phase) = match act {
                    PathAct::Set { pts, phase } => (pts, *phase),
                    // all of them go along, where tracking has taken them as well
                    PathAct::Moved { pts: new, phase, .. } => {
                        let (Some(a), Some(b)) = (path.first(), new.first()) else { continue };
                        let on = |v: Vec2| placed.as_ref().map_or(v, |l| l.to_layer(v));
                        let n = div(on(b.p) - on(a.p), size);
                        let label = format!("{} · {name}", w.def("track_pos").map_or("", param_name));
                        let mut c = json!({"op": "place", "target": addr, "values": {"track_pos": pair(vec2(d[0] + n.x, d[1] + n.y), 5)}});
                        if e.mask_params.animated("track_pos") {
                            (c["key"], c["at"]) = (json!(true), json!("playhead"))
                        }
                        s.set(ui, *phase, &label, "mask", c);
                        continue;
                    }
                    PathAct::Soft { .. } => continue,
                };
                let points: Vec<Value> = new
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let feather = pts.get(i).filter(|_| pts.len() == new.len()).map_or([0.0; 2], |p| p.feather);
                        json!({"p": back(p.p), "in": back(p.hin), "out": back(p.hout), "feather": feather})
                    })
                    .collect();
                let l = format!("{} · {name}", tr("viewer.shape"));
                s.set(ui, phase, &l, "mask", json!({"op": "set", "target": addr, "shape": x.id.to_string(), "points": points, "at": "playhead"}))
            }
            busy |= o.busy
        }
        busy
    }
}
