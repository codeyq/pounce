//! Handles of the nodes of a composition: corners, boxes, outlines. Shown where the composition lies on the frame as it is (its clip is not moved).
use super::*;
use pn_model::vector::VPoint;

impl Controls {
    pub(super) fn comp(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, comp: Id, node: Id) -> bool {
        let Some(n) = s.comp_node(comp, node).cloned() else { return false };
        let Some(sc) = n.schema() else { return false };
        let Some(c) = s.comp_clip(comp).filter(|c| shown(s, c)) else { return false };
        if !Placed::of(&s.f.p, q, &c, s.f.t).full() {
            return false;
        }
        let t = s.comp_time(comp);
        let size = g.map.size;
        let addr = format!("comp:{comp}/{node}");
        let name = crate::comp::node_name(&n);
        let why = locked(s, c.id).then(|| tr("viewer.locked").text);
        let look = OscLook { off: !n.enabled, locked: why, ..self.look(s, &name, &addr, true) };
        let get = |p: &str| sc.find(p).map(|i| n.params.get(sc, i, t));
        let has = |p: &str, ty: ParamType| sc.def(p).is_some_and(|d| d.ty == ty);
        let set = |ui: &mut Ui, s: &mut Session, phase: EditPhase, vals: Value| {
            let p = vals.as_object().and_then(|o| o.keys().next().cloned()).unwrap_or_default();
            let l = format!("{} · {name}", sc.def(&p).map_or("", param_name));
            s.set(ui, phase, &l, "param_set", json!({"targets": [addr], "values": vals, "at": "playhead"}));
        };
        if has("top_left", ParamType::Vec2) {
            let ids = ["top_left", "top_right", "bottom_right", "bottom_left"];
            let v = ids.map(|p| get(p).unwrap_or_default());
            let o = g.corner_pin(ui, "pin", &v.map(|p| mul(vec2(p[0], p[1]), size)), &look);
            if let Some(x) = &o.edit {
                let vals: serde_json::Map<String, Value> = ids.iter().enumerate().map(|(i, p)| (p.to_string(), pair(div(x.value[i], size), 5))).collect();
                set(ui, s, x.phase, Value::Object(vals))
            }
            return o.busy;
        }
        // where tracking has taken it
        let tp = get("track_pos").unwrap_or_default();
        let (ts, ta) = (get("track_scale").map_or(1.0, |v| v[0].max(1e-3)), get("track_rotation").map_or(0.0, |v| v[0]));
        let moved = vec2(tp[0], tp[1]);
        if !n.shapes.is_empty() {
            return self.outlines_of(ui, s, g, &n, &addr, &look, t, (moved, ts, ta));
        }
        if !has("center", ParamType::Vec2) {
            let mut busy = false;
            for (i, d) in sc.defs.iter().enumerate().filter(|(_, d)| d.ty == ParamType::Vec2 && is_place(d)) {
                let v = n.params.get(sc, i, t);
                let l = format!("{} · {name}", param_name(d));
                busy |= self.place(ui, s, g, &look, (i, d), vec2(v[0], v[1]), &addr, &l)
            }
            return busy;
        }
        let ce = get("center").unwrap_or([0.5; 4]);
        let center = mul(vec2(ce[0], ce[1]) + moved, size);
        let rot = get("rotation").map_or(0.0, |r| r[0]) + ta;
        // a size in the frame, a size in pixels of a 1080-line picture, or a scale of the frame
        let k1080 = size.y / 1080.0;
        let (full, unit, half) = match (n.kind.as_str(), has("size", ParamType::Vec2), has("scale", ParamType::Vec2)) {
            (k, true, _) => {
                let v = get("size").unwrap_or_default();
                if k == "shape" { (vec2(v[0], v[1]) * k1080, vec2(k1080, k1080), 1.0) } else { (mul(vec2(v[0], v[1]), size) * 2.0, size, 0.5) }
            }
            (_, _, true) => {
                let v = get("scale").unwrap_or([1.0; 4]);
                (mul(vec2(v[0], v[1]), size), size, 1.0)
            }
            _ => return false,
        };
        let scales = !has("size", ParamType::Vec2);
        // transforms turn about their pivot, which stands at the centre
        let pv = get("pivot").map_or(vec2(0.0, 0.0), |p| vec2(0.5 - p[0], 0.5 - p[1]));
        let mid = center + turn(mul(pv, full), rot);
        let geom = BoxGeom { center: mid, size: full * ts, rotation: rot, anchor: center, ..Default::default() };
        let look = OscLook { numbers: true, ..look };
        let round_shape = n.kind == "mask.ellipse";
        let opts = if scales { BoxOpts::transform(look, size) } else { BoxOpts { soft: Soft::None, ..BoxOpts::window(look, if round_shape { BoxShape::Ellipse } else { BoxShape::Rect }) } };
        let o = g.boxed(ui, "node", &geom, &opts);
        self.behind(ui, s, &o, Obj::CompNode(comp, node), |p| {
            (
                false,
                match p {
                    OscPart::Rotate => &["rotation"],
                    OscPart::Anchor | OscPart::Body => &["center"],
                    _ if scales => &["scale"],
                    _ => &["size"],
                },
            )
        });
        if let Some(x) = &o.edit {
            let v = &x.value;
            let vals = match x.part {
                OscPart::Body => json!({"center": pair(div(center + (v.center - mid), size) - moved, 5)}),
                OscPart::Anchor => json!({"center": pair(div(v.anchor, size) - moved, 5)}),
                OscPart::Rotate => json!({"rotation": round(v.rotation - ta, 2)}),
                _ if scales => json!({"scale": pair(div(v.size, unit), 4)}),
                _ => json!({"size": pair(div(v.size * (half / ts), unit), if round_shape || half < 1.0 { 5 } else { 1 })}),
            };
            set(ui, s, x.phase, vals)
        }
        o.busy
    }
    /// The outlines of a mask or shape node. A change at the playhead is a keyed state where the outline moves.
    #[allow(clippy::too_many_arguments)]
    fn outlines_of(&mut self, ui: &mut Ui, s: &mut Session, g: &Gizmos, n: &pn_model::comp::CompNode, addr: &str, look: &OscLook, t: Time, (moved, ts, ta): (Vec2, f32, f32)) -> bool {
        let size = g.map.size;
        // all of them turn about the middle of their points
        let all: Vec<VPoint> = n.shapes.iter().filter(|x| !x.off).flat_map(|x| x.at(t)).collect();
        let mid = all.iter().fold(vec2(0.0, 0.0), |m, p| m + vec2(p.p[0], p.p[1])) * (1.0 / all.len().max(1) as f32);
        let to = |p: [f32; 2]| mul(mid + moved, size) + turn(mul(vec2(p[0], p[1]) - mid, size) * ts, ta);
        let back = |v: Vec2| {
            let d = div(turn(v - mul(mid + moved, size), -ta) * (1.0 / ts), size) + mid;
            [round(d.x, 5), round(d.y, 5)]
        };
        let mut busy = false;
        for x in n.shapes.iter().filter(|x| !x.off) {
            let pts = x.at(t);
            let path: Vec<PathPoint> = pts.iter().map(|p| PathPoint { p: to(p.p), hin: to(p.h_in), hout: to(p.h_out) }).collect();
            let bezier = pts.iter().any(|p| p.h_in != p.p || p.h_out != p.p);
            let a: Arc<str> = format!("{addr}.outline{}", x.id).into();
            let key_of = |i: usize| Obj::Point(a.clone(), i as u32);
            let mut sel = std::mem::replace(&mut s.sub, Selection::with_kind(Obj::kind_key));
            let o = g.path(ui, &format!("outline.{}", x.id), &path, bezier, &mut sel, &key_of, look);
            s.sub = sel;
            // without points the node is the subject again
            if s.sub.is_empty() {
                if let Some(o) = owner_of(addr) {
                    s.set_sub(o)
                }
            }
            for act in &o.acts {
                let (new, phase) = match act {
                    PathAct::Set { pts, phase } | PathAct::Moved { pts, phase, .. } => (pts, *phase),
                };
                let points: Vec<Value> = new
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let (c, l, r) = (back(p.p), back(p.hin), back(p.hout));
                        let feather = pts.get(i).filter(|_| pts.len() == new.len()).map_or([0.0; 2], |p| p.feather);
                        json!({"p": c, "in": l, "out": r, "feather": feather})
                    })
                    .collect();
                let l = format!("{} · {}", tr("viewer.shape"), crate::comp::node_name(n));
                let comp = addr.split('/').next().unwrap_or(addr);
                s.set(ui, phase, &l, "comp", json!({"op": "shape_set", "comp": comp, "node": addr, "shape": x.id.to_string(), "points": points, "at": "playhead"}))
            }
            busy |= o.busy
        }
        busy
    }
}
