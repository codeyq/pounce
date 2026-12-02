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
        if n.kind == "warp.grid" {
            return self.grid_of(ui, s, g, &n, &addr, &look, t);
        }
        if n.kind == "channel.crypto" {
            return self.pick_of(ui, s, g, &n, &addr, &look);
        }
        // a drag beside the points of strokes draws one more
        let drawn = matches!(n.kind.as_str(), "paint" | "mask.paint") && self.stroke_of(ui, s, g, &n, &addr, &look, t, (moved, ts, ta));
        if n.shapes.is_empty() && matches!(n.kind.as_str(), "paint" | "mask.paint") {
            return drawn;
        }
        if !n.shapes.is_empty() {
            return drawn | self.outlines_of(ui, s, g, &n, &addr, &look, t, (moved, ts, ta));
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
                if k == "shape" || k.starts_with("shape.") { (vec2(v[0], v[1]) * k1080, vec2(k1080, k1080), 1.0) } else { (mul(vec2(v[0], v[1]), size) * 2.0, size, 0.5) }
            }
            (_, _, true) => {
                let v = get("scale").unwrap_or([1.0; 4]);
                (mul(vec2(v[0], v[1]), size), size, 1.0)
            }
            // a place alone
            _ => {
                let Some((i, d)) = sc.defs.iter().enumerate().find(|(_, d)| d.id == "center") else { return false };
                let l = format!("{} · {name}", param_name(d));
                return self.place(ui, s, g, &look, (i, d), vec2(ce[0], ce[1]), &addr, &l);
            }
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
    /// A stroke that is drawn by hand, with the pressure of a tablet or a trackpad; with ⌥ it takes away.
    #[allow(clippy::too_many_arguments)]
    fn stroke_of(&mut self, ui: &mut Ui, s: &mut Session, g: &Gizmos, n: &pn_model::comp::CompNode, addr: &str, look: &OscLook, t: Time, (moved, ts, ta): (Vec2, f32, f32)) -> bool {
        if look.locked.is_some() || s.f.playing {
            self.stroke = None;
            return false;
        }
        let id = ui.make_id("stroke");
        let o = ui.interact(g.area, id, Sense::DRAG);
        if o.hovered || o.held {
            ui.cursor(Cursor::Crosshair);
        }
        let press = |ui: &Ui| if ui.input.pressure.1 > 0.0 { ui.input.pressure.1.clamp(0.05, 1.0) } else { 1.0 };
        if o.drag_started && o.button == MouseButton::Left {
            let p = press(ui);
            self.stroke = Some(vec![(o.origin, p)]);
        }
        let Some(mut v) = self.stroke.take() else { return false };
        if o.cancelled {
            return false;
        }
        let m = ui.input.mouse;
        if v.last().is_none_or(|l| (l.0 - m).len() > 1.5) {
            v.push((m, press(ui)));
        }
        let pts: Vec<Vec2> = v.iter().map(|x| x.0).collect();
        g.line(ui, &pts, false, look, true);
        if !o.drag_ended && o.held {
            self.stroke = Some(v);
            return true;
        }
        // as few points as it needs, where the strokes are without their track
        let keep = simplified(&pts, 0.75);
        let size = g.map.size;
        let all: Vec<VPoint> = n.shapes.iter().filter(|x| !x.off).flat_map(|x| x.at(t)).collect();
        let mid = if all.is_empty() { vec2(0.5, 0.5) } else { all.iter().fold(vec2(0.0, 0.0), |m, p| m + vec2(p.p[0], p.p[1])) * (1.0 / all.len() as f32) };
        let back = |p: Vec2| {
            let d = div(turn(g.map.to_picture(p) - mul(mid + moved, size), -ta) * (1.0 / ts), size) + mid;
            [round(d.x, 5), round(d.y, 5)]
        };
        let points: Vec<Value> = keep.iter().map(|i| json!(back(v[*i].0))).collect();
        if points.len() < 2 {
            return false;
        }
        let pressure: Vec<f32> = keep.iter().map(|i| round(v[*i].1, 3) as f32).collect();
        let label = format!("{} · {}", tr("viewer.stroke"), crate::comp::node_name(n));
        let comp = addr.split('/').next().unwrap_or(addr);
        let op = if ui.input.mods.alt() { "subtract" } else { "add" };
        let mut a = json!({"op": "shape_add", "comp": comp, "node": addr, "shape": "path", "points": points, "open": true, "smooth": true, "op_with": op, "label": label});
        if n.kind == "paint" && pressure.iter().any(|p| *p < 1.0) {
            a["pressure"] = json!(pressure)
        }
        s.run(ui, "comp", a);
        true
    }
    /// The points of a grid that the picture is warped by: each is taken where the picture goes there.
    #[allow(clippy::too_many_arguments)]
    fn grid_of(&mut self, ui: &mut Ui, s: &mut Session, g: &Gizmos, n: &pn_model::comp::CompNode, addr: &str, look: &OscLook, t: Time) -> bool {
        let size = g.map.size;
        let Some(sh) = n.shapes.iter().find(|x| !x.off).cloned() else { return false };
        let pts = sh.at(t);
        let Some(sc) = n.schema() else { return false };
        let of = |p: &str| n.params.float(sc, p, t).round().clamp(1.0, 16.0) as usize;
        let (c, r) = (of("columns"), of("rows"));
        if pts.len() != (c + 1) * (r + 1) {
            return false;
        }
        let at: Vec<Vec2> = pts.iter().map(|p| g.map.to_screen(mul(vec2(p.p[0], p.p[1]), size))).collect();
        for j in 0..=r {
            let row: Vec<Vec2> = (0..=c).map(|i| at[j * (c + 1) + i]).collect();
            g.line(ui, &row, false, look, false);
        }
        for i in 0..=c {
            let col: Vec<Vec2> = (0..=r).map(|j| at[j * (c + 1) + i]).collect();
            g.line(ui, &col, false, look, false);
        }
        if look.locked.is_some() {
            return false;
        }
        let label = format!("{} · {}", tr("viewer.shape"), crate::comp::node_name(n));
        let comp = addr.split('/').next().unwrap_or(addr).to_string();
        let args = |pts: &[VPoint]| {
            // (what is not moved stays to the last bit)
            let points: Vec<Value> = pts.iter().map(|p| json!([p.p[0], p.p[1]])).collect();
            json!({"op": "shape_set", "comp": comp, "node": addr, "shape": sh.id.to_string(), "points": points, "at": "playhead"})
        };
        let mut busy = false;
        for (i, p) in at.iter().enumerate() {
            let id = ui.make_id(("grid", i));
            let live = self.grid.is_some_and(|x| x.0 == i);
            let o = g.handle(ui, id, &format!("grid{i}"), tr("viewer.shape").text, HandleKind::Point { selected: false }, *p, 0.0, live);
            if o.drag_started && o.button == MouseButton::Left {
                self.grid = Some((i, vec2(pts[i].p[0], pts[i].p[1]), false));
            }
            let Some((_, start, began)) = self.grid.filter(|x| x.0 == i) else { continue };
            busy = true;
            let moved = |v: Vec2| {
                let mut q = pts.clone();
                q[i] = VPoint::corner(v.x, v.y);
                q
            };
            if o.cancelled {
                self.grid = None;
                if began {
                    s.set(ui, EditPhase::Cancel, &label, "comp", args(&moved(start)));
                }
            } else if o.drag_ended || !o.held && !o.dragging {
                self.grid = None;
                if began {
                    s.set(ui, EditPhase::End, &label, "comp", args(&pts));
                }
            } else if o.total != vec2(0.0, 0.0) {
                let v = start + div(g.map.travel(o.total), size);
                let phase = if began { EditPhase::Change } else { EditPhase::Begin };
                self.grid = Some((i, start, true));
                s.set(ui, phase, &label, "comp", args(&moved(v)));
            }
        }
        busy
    }
    /// A press on the picture takes the thing that is there into the matte, or out of it.
    fn pick_of(&mut self, ui: &mut Ui, s: &mut Session, g: &Gizmos, n: &pn_model::comp::CompNode, addr: &str, look: &OscLook) -> bool {
        if look.locked.is_some() || n.media == 0 {
            return false;
        }
        let id = ui.make_id("crypto");
        let o = ui.interact(g.area, id, Sense::CLICK);
        if o.hovered {
            ui.cursor(Cursor::Crosshair);
        }
        if o.clicked {
            let p = div(g.map.to_picture(ui.input.mouse), g.map.size);
            let comp = addr.split('/').next().unwrap_or(addr);
            let label = format!("{} · {}", tr("viewer.pick_thing"), crate::comp::node_name(n));
            s.run(ui, "comp", json!({"op": "pick", "comp": comp, "node": addr, "at_xy": [round(p.x, 5), round(p.y, 5)], "add": !ui.input.mods.alt(), "label": label}));
        }
        o.held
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
                    PathAct::Soft { .. } => continue,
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

/// The points of a line that are needed so that it is nowhere further off than so many points of the screen (Ramer, Douglas, Peucker), at most 256.
pub(super) fn simplified(v: &[Vec2], tol: f32) -> Vec<usize> {
    let mut tol = tol;
    loop {
        let mut keep = vec![false; v.len()];
        if v.is_empty() {
            return vec![];
        }
        (keep[0], keep[v.len() - 1]) = (true, true);
        let mut todo = vec![(0, v.len() - 1)];
        while let Some((a, b)) = todo.pop() {
            let e = v[b] - v[a];
            let l = e.len().max(1e-6);
            let off = |i: usize| {
                let d = v[i] - v[a];
                if e.len() < 1e-6 { d.len() } else { (d.x * e.y - d.y * e.x).abs() / l }
            };
            if let Some(i) = (a + 1..b).max_by(|x, y| off(*x).total_cmp(&off(*y))).filter(|i| off(*i) > tol) {
                keep[i] = true;
                todo.push((a, i));
                todo.push((i, b));
            }
        }
        let out: Vec<usize> = (0..v.len()).filter(|i| keep[*i]).collect();
        if out.len() <= 256 {
            return out;
        }
        tol *= 1.5
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_stroke_keeps_the_points_it_needs() {
        let line: Vec<Vec2> = (0..100).map(|i| vec2(i as f32, 0.3 * (i as f32 * 0.1).sin())).collect();
        assert_eq!(simplified(&line, 0.75), [0, 99]);
        let corner: Vec<Vec2> = (0..50).map(|i| vec2(i as f32, 0.0)).chain((0..50).map(|i| vec2(50.0, i as f32))).collect();
        let k = simplified(&corner, 0.75);
        assert!(k.len() == 3 && corner[k[1]] == vec2(50.0, 0.0), "{k:?}");
        let wild: Vec<Vec2> = (0..5000).map(|i| vec2(i as f32, if i % 2 == 0 { 0.0 } else { 9.0 })).collect();
        assert!(simplified(&wild, 0.75).len() <= 256);
        assert_eq!(simplified(&[vec2(1.0, 1.0)], 1.0), [0]);
    }
}
