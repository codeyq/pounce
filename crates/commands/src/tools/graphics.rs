//! Shapes, callouts and counters (title-shapes, title-callouts) as compositions whose settings are published; outlines that limit effects
//! (fx-masking).
use super::*;
use pn_model::comp::Comp;
use pn_model::comp_kinds;
use pn_model::edit as ed;
use pn_model::graphics::{self, MAGNIFIER};
use pn_model::vector::{self, VShape};
use pn_model::{Interp, Keyframe, ParamSchema};
use std::sync::Arc;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "generator", title: "Shapes and callouts", zh: "图形与标注", core: false, ro: false, destr: false, idem: false, ops: &["list", "add", "flight", "spectrum", "chapters"],
            desc: "Drawn graphics as clips: op=list what there is, with parameters ; add(type, at?, dur?, track?, values?) shape (rectangle, ellipse, polygon, star, line, arrow) or callout.arrow / callout.circle / callout.box (drawn on), callout.counter (a number that runs from one value to another), callout.progress (a bar with its percentage), values.anim of callouts: draw (default), fade, pop, none ; shape with values.type=path takes points of a pen path (smooth?, open?) ; callout.magnifier(clip, at?, dur?) enlarges a part of the picture of a clip, as an effect of it: it comes at the beginning of the clip and leaves at its end, or at `at` and after `dur`. Set values later with param_set target generator:<clip> (fx:<id> for the magnifier); every graphic is a composition, so comp and keyframe work on it too ; flight(clips?: none = all of the timeline, units?, show?, words?) lays what a drone wrote of its flight over its clips, changing with the picture: height, speed, distance flown and the route ; spectrum(target=master | an audio track | clip:<id>, from?, to?, values?) analyses that sound and lays an audio spectrum over the picture that moves with it: values style=bars|mirrored|wave|ring, color, color_b, count, thickness, width, height, position ; with clip=<one that is there> it hears the sound again after it was changed ; chapters(from?, to?, edge=bottom|top, names=true) lays a bar over the picture that says how far the film is, with the names of its chapters (markers); called again it takes the place of the one that is there. Other generators: edit place.",
            schema: || obj(json!({"type": en(&TYPES, "What to add."), "at": time_s(), "dur": dur_s("Length (default 5 s)."), "track": st("Video track."), "clip": st("callout.magnifier: the clip. spectrum: one that is to hear again."), "target": st("spectrum: whose sound: master (default), an audio track (A1), or clip:<id>."), "from": time_s(), "to": time_s(), "points": super::comp::points_s("shape, values.type=path: the pen path, 0..1 of the frame."), "smooth": boolean("points: a curve through them."), "open": boolean("points: a line that is not closed."), "values": free("Parameters by id."), "clips": strs("flight: the clips."), "units": en(super::flight::UNITS, "flight: metres and km/h (default), or feet and mph."), "show": strs("flight: of height, speed, distance, route (default: all that are known)."), "edge": en(super::chapter_bar::EDGES, "chapters: where the bar lies (default bottom)."), "names": boolean("chapters: with the names (default true)."), "words": strs("flight: what height, speed and distance are called in the picture."), "timeline": tl_s()})), run: generator }.into(),
    ]
}
const TYPES: [&str; 7] = ["shape", "callout.arrow", "callout.circle", "callout.box", "callout.counter", "callout.progress", MAGNIFIER];
/// What their settings are called, in Chinese. (A name that the setting has by itself has its own translation.)
const WORDS: [(&str, &str); 25] = [
    ("Center", "中心"),
    ("Size", "大小"),
    ("Rotation", "旋转"),
    ("Colour", "颜色"),
    ("Width", "宽度"),
    ("Length", "长度"),
    ("Fill Opacity", "填充不透明度"),
    ("Sides", "边数 / 角数"),
    ("Dash", "虚线长度"),
    ("Arrow Head", "箭头大小"),
    ("Heads", "箭头位置"),
    ("Stroke Width", "描边宽度"),
    ("Progress", "进度"),
    ("Text Size", "字号"),
    ("Text Colour", "文字颜色"),
    ("Text Position", "文字位置"),
    ("Looks at", "放大位置"),
    ("Enlargement", "放大倍数"),
    ("Ring Colour", "边框颜色"),
    ("Ring Width", "边框粗细"),
    ("Comes after", "出现于（秒）"),
    ("Stays for", "停留时长（秒）"),
    ("Height", "高度"),
    ("Speed", "速度"),
    ("Distance", "距离"),
];

// ------------------------------------------------------------------ building
pub(super) struct Build<'a> {
    pub(super) p: &'a mut Project,
    pub(super) id: Id,
    x: f32,
}
impl<'a> Build<'a> {
    pub(super) fn new(p: &'a mut Project, id: Id) -> Build<'a> {
        Build { p, id, x: -160.0 }
    }
    pub(super) fn node(&mut self, kind: &str, label: &str, values: Value) -> Result<Id> {
        let k = comp_kinds::kind(kind).with_context(|| format!("no kind '{kind}'"))?;
        let mut params = ParamSet::default();
        for (id, v) in values.as_object().into_iter().flatten() {
            params.set_json(k.schema, id, v, None)?
        }
        self.x += 160.0;
        ed::add_comp_node(self.p, self.id, &ed::NewNode { kind: kind.into(), label: label.into(), pos: Some([self.x, 0.0]), params, ..Default::default() })
    }
    pub(super) fn wire(&mut self, from: Id, to: Id, port: &str) -> Result<()> {
        let i = match to {
            0 => 0,
            _ => self.p.comp(self.id).and_then(|c| c.find(to)).and_then(|n| n.info()).and_then(|k| k.port_named(port)).with_context(|| format!("no port {port}"))?,
        };
        ed::connect_comp_nodes(self.p, self.id, from, to, i)
    }
    pub(super) fn change(&mut self, node: Id, f: impl FnOnce(&mut ParamSet, &'static ParamSchema) -> Result<()>) -> Result<()> {
        ed::mutate_comp(self.p, self.id, |_, c| {
            let n = c.find_mut(node).context("node")?;
            let s = n.schema().context("kind")?;
            f(&mut n.params, s)
        })
    }
    /// Values at times in seconds, eased.
    fn keys(&mut self, node: Id, param: &str, keys: &[(f64, f32)]) -> Result<()> {
        let k: Vec<Keyframe> = keys.iter().map(|(t, v)| Keyframe { interp: Interp::Bezier, ease: [0.3, 0.0, 0.1, 1.0], ..Keyframe::new(Time::from_secs(*t), *v) }).collect();
        self.change(node, |p, s| p.set_keys(s, param, k))
    }
    /// The same for both directions at once.
    fn pairs(&mut self, node: Id, param: &str, keys: &[(f64, f32)]) -> Result<()> {
        let k: Vec<Keyframe> = keys.iter().map(|(t, v)| Keyframe { interp: Interp::Bezier, ease: [0.3, 0.0, 0.1, 1.0], ..Keyframe::vec(Time::from_secs(*t), [*v, *v, 0.0, 0.0]) }).collect();
        self.change(node, |p, s| p.set_keys(s, param, k))
    }
    pub(super) fn link(&mut self, node: Id, param: &str, text: String) -> Result<()> {
        self.change(node, |p, s| p.set_link(s, param, &text))
    }
    pub(super) fn publish(&mut self, node: Id, params: &[(&str, &str)]) -> Result<()> {
        let schema = self.p.comp(self.id).and_then(|c| c.find(node)).and_then(|n| n.schema()).context("kind")?;
        for (p, name) in params {
            let id = ed::publish(self.p, self.id, node, p, name)?;
            let own = schema.def(p).filter(|d| d.en == *name).map(|d| d.zh);
            let zh = own.or_else(|| WORDS.iter().find(|w| w.0 == *name).map(|w| w.1)).unwrap_or_default();
            ed::mutate_comp(self.p, self.id, |_, c| {
                if let Some(x) = c.published.iter_mut().find(|x| x.id == id) {
                    x.name_zh = zh.into()
                }
                Ok(())
            })?
        }
        Ok(())
    }
}
const DRAW: f64 = 0.6;
const LENGTH: f64 = 5.0;
/// How callouts come and go; `draw` is what they do when nothing is said (a number counts in any case).
const ANIMS: [&str; 4] = ["draw", "fade", "pop", "none"];
/// A new composition of one of `TYPES`.
fn built(p: &mut Project, kind: &str, anim: &str) -> Result<Id> {
    let name = match kind {
        "shape" => "Shape",
        "callout.arrow" => "Arrow",
        "callout.circle" => "Circle",
        "callout.box" => "Box",
        "callout.counter" => "Counter",
        "callout.progress" => "Progress",
        MAGNIFIER => "Magnifier",
        k => match k.strip_prefix("shape/").and(graphics::graphic(k)) {
            Some(g) => g.en,
            None => bail!("there is no graphic '{k}'. Available: {}", TYPES.join(", ")),
        },
    };
    let (kind, shape) = kind.split_once('/').unwrap_or((kind, "rectangle"));
    let id = ed::new_comp(p, name);
    ed::mutate_comp(p, id, |_, c| {
        c.nodes.clear();
        c.output = 0;
        if kind != "shape" && kind != MAGNIFIER {
            (c.duration, c.intro, c.outro) = (Time::from_secs(LENGTH), Time::from_secs(1.0), Time::from_secs(DRAW))
        }
        Ok(())
    })?;
    let b = &mut Build::new(p, id);
    let end = [(LENGTH - DRAW, 100.0), (LENGTH - 0.05, 0.0)];
    let fade = [(0.0, 0.0), (DRAW, 100.0), end[0], end[1]];
    let accent = "#ffc400";
    match kind {
        "shape" => {
            let v = match shape {
                "ellipse" | "polygon" => json!({"size": [360, 360]}),
                "star" => json!({"size": [420, 420]}),
                "line" => json!({"size": [600, 0], "stroke": true, "stroke_width": 10}),
                "arrow" => json!({"size": [600, 0], "stroke": true, "stroke_width": 14, "head": 60, "join": "round"}),
                _ => json!({}),
            };
            let s = b.node("shape", "Shape", with(v, if shape == "rectangle" { json!({}) } else { json!({"type": shape}) }))?;
            b.wire(s, 0, "")?;
            b.publish(s, &[("type", "Type"), ("center", "Center"), ("size", "Size"), ("rotation", "Rotation"), ("radius", "Corner Radius"), ("sides", "Sides"), ("inner", "Inner Radius"), ("fill", "Fill"), ("fill_color", "Fill Colour"), ("stroke", "Stroke"), ("stroke_color", "Stroke Colour"), ("stroke_width", "Stroke Width"), ("dash", "Dash"), ("gap", "Gap"), ("trim_start", "Trim Start"), ("trim_end", "Trim End"), ("softness", "Softness"), ("opacity", "Opacity"), ("head", "Arrow Head"), ("heads", "Heads"), ("cap", "Cap"), ("join", "Join")])?
        }
        "callout.arrow" | "callout.circle" | "callout.box" => {
            let v = match kind {
                "callout.arrow" => json!({"type": "arrow", "size": [420, 0], "rotation": 35, "fill": false, "stroke": true, "stroke_width": 14, "stroke_color": accent, "cap": "round", "join": "round", "head": 60}),
                "callout.circle" => json!({"type": "ellipse", "size": [360, 360], "fill": false, "stroke": true, "stroke_width": 10, "stroke_color": accent, "cap": "round", "rotation": -90}),
                _ => json!({"type": "rectangle", "size": [520, 300], "radius": 12, "fill": true, "fill_color": accent, "fill_opacity": 18, "stroke": true, "stroke_width": 8, "stroke_color": accent, "cap": "round", "join": "round"}),
            };
            let s = b.node("shape", name, v)?;
            b.wire(s, 0, "")?;
            match anim {
                // drawn on, faded off
                "draw" => {
                    b.keys(s, "trim_end", &[(0.0, 0.0), (DRAW, 100.0)])?;
                    b.keys(s, "opacity", &end)?
                }
                "fade" => b.keys(s, "opacity", &fade)?,
                "pop" => {
                    b.keys(s, "scale", &[(0.0, 0.0), (DRAW * 0.6, 1.12), (DRAW, 1.0)])?;
                    b.keys(s, "opacity", &end)?
                }
                _ => {}
            }
            let mut list = vec![("center", "Center"), ("size", "Size"), ("rotation", "Rotation"), ("stroke_color", "Colour"), ("stroke_width", "Width")];
            match kind {
                "callout.arrow" => list.extend([("head", "Arrow Head"), ("heads", "Heads")]),
                "callout.box" => list.extend([("radius", "Corner Radius"), ("fill_color", "Fill Colour"), ("fill_opacity", "Fill Opacity")]),
                _ => {}
            }
            b.publish(s, &list)?
        }
        "callout.counter" | "callout.progress" => {
            let c = b.node("control", "Control", json!({"from": 0, "to": 100, "suffix": if kind == "callout.progress" { " %" } else { "" }}))?;
            // how far the number is: 0 to 1
            b.keys(c, "a", &[(0.0, 0.0), (1.0, 1.0)])?;
            b.link(c, "value", "@this.from + (@this.to - @this.from) * @this.a".into())?;
            let t = b.node("text", "Number", json!({"size": if kind == "callout.progress" { 48 } else { 140 }, "position": [0.5, if kind == "callout.progress" { 0.43 } else { 0.5 }]}))?;
            b.link(t, "text", format!("@comp/{c}.prefix & text(@comp/{c}.value, @comp/{c}.decimals, @comp/{c}.group) & @comp/{c}.suffix"))?;
            let mut shown = t;
            if kind == "callout.progress" {
                let bar = json!({"type": "line", "size": [900, 0], "fill": false, "stroke": true, "stroke_width": 26, "cap": "round", "center": [0.5, 0.5]});
                let back = b.node("shape", "Track", with(bar.clone(), json!({"stroke_color": "#ffffff", "stroke_opacity": 25})))?;
                let front = b.node("shape", "Bar", with(bar, json!({"stroke_color": accent})))?;
                b.link(front, "trim_end", format!("clamp(@comp/{c}.value, 0, 100)"))?;
                for k in ["center", "size", "rotation", "stroke_width"] {
                    b.link(back, k, format!("@comp/{front}.{k}"))?
                }
                let m = b.node("merge", "", json!({}))?;
                b.wire(back, m, "bg")?;
                b.wire(front, m, "fg")?;
                let n = b.node("merge", "", json!({}))?;
                b.wire(m, n, "bg")?;
                b.wire(t, n, "fg")?;
                shown = n;
                b.publish(front, &[("center", "Center"), ("size", "Length"), ("stroke_width", "Width"), ("stroke_color", "Colour")])?
            }
            if anim == "pop" {
                let big = b.node("transform", "Pop", json!({}))?;
                b.wire(shown, big, "image")?;
                b.pairs(big, "scale", &[(0.0, 0.0), (DRAW * 0.6, 1.12), (DRAW, 1.0)])?;
                shown = big
            }
            let g = b.node("dissolve", "Fade", json!({"amount": 0}))?;
            b.wire(shown, g, "a")?;
            match anim {
                "draw" | "pop" => b.keys(g, "amount", &end.map(|k| (k.0, 100.0 - k.1)))?,
                "fade" => b.keys(g, "amount", &fade.map(|k| (k.0, 100.0 - k.1)))?,
                _ => {}
            }
            b.wire(g, 0, "")?;
            b.publish(c, &[("from", "From"), ("to", "To"), ("decimals", "Decimals"), ("group", "Group thousands"), ("prefix", "Before"), ("suffix", "After"), ("a", "Progress")])?;
            b.publish(t, &[("font", "Font"), ("size", "Text Size"), ("color", "Text Colour"), ("position", "Text Position")])?
        }
        _ => {
            let i = b.node("input", "Picture", json!({}))?;
            let big = b.node("transform", "Enlarged", json!({"scale": [2, 2]}))?;
            let lens = b.node("mask.ellipse", "Lens", json!({"center": [0.7, 0.35], "size": [0.28, 0.28]}))?;
            let m = b.node("merge", "", json!({}))?;
            let ring = b.node("shape", "Ring", json!({"type": "ellipse", "fill": false, "stroke": true, "stroke_width": 8, "stroke_color": "#ffffff", "trim_offset": 75}))?;
            let n = b.node("merge", "", json!({}))?;
            b.wire(i, big, "image")?;
            b.wire(i, m, "bg")?;
            b.wire(big, m, "fg")?;
            b.wire(lens, m, "mask")?;
            b.wire(m, n, "bg")?;
            b.wire(ring, n, "fg")?;
            b.wire(n, 0, "")?;
            let c = b.node("control", "Control", json!({"point": [0.5, 0.5]}))?;
            // what is under the point lies in the middle of the lens
            b.link(big, "pivot", format!("@comp/{c}.point"))?;
            // (a node's centre is where the middle of its picture goes when that is the pivot)
            b.link(big, "center", format!("@comp/{lens}.center - @comp/{c}.point + vec(0.5, 0.5)"))?;
            b.link(ring, "center", format!("@comp/{lens}.center"))?;
            // the lens is in shares of the frame, the ring in pixels at 1080 lines
            b.link(ring, "size", format!("vec(@comp/{lens}.size.x * 2160 * width / height, @comp/{lens}.size.y * 2160)"))?;
            // It comes and leaves with the clip, however that is trimmed: seconds since it came (c), how long it is there (value), how long it takes to come
            // and to leave (to). What comes after a while stays for a while or to the end of the clip.
            b.link(c, "c", "elapsed - @this.a".into())?;
            b.link(c, "value", "max(@this.b > 0 ? min(@this.b, duration - @this.a) : duration - @this.a, 0.001)".into())?;
            b.link(c, "to", format!("min({DRAW}, @this.value * 0.4)"))?;
            let (t, n, d) = (format!("@comp/{c}.c"), format!("@comp/{c}.value"), format!("@comp/{c}.to"));
            let (came, stays) = (format!("smoothstep(0, {d}, {t})"), format!("(1 - smoothstep({n} - {d}, {n} - {d} * 0.08, {t}))"));
            match anim {
                // (its size is published: one that is set would take the place of the keys)
                "pop" => {
                    b.link(lens, "track_scale", format!("{t} < {d} * 0.6 ? lerp(0.01, 1.08, smoothstep(0, {d} * 0.6, {t})) : lerp(1.08, 1, smoothstep({d} * 0.6, {d}, {t}))"))?;
                    b.link(ring, "scale", format!("@comp/{lens}.track_scale"))?;
                    for x in [lens, ring] {
                        b.link(x, "opacity", format!("100 * ({t} > 0 ? 1 : 0) * {stays}"))?
                    }
                }
                "none" => {
                    for x in [lens, ring] {
                        b.link(x, "opacity", format!("{t} >= 0 && {t} < {n} ? 100 : 0"))?
                    }
                }
                "fade" => {
                    for x in [lens, ring] {
                        b.link(x, "opacity", format!("100 * {came} * {stays}"))?
                    }
                }
                // the ring is drawn round, what is in it comes meanwhile
                _ => {
                    b.link(ring, "trim_end", format!("100 * {came}"))?;
                    b.link(ring, "opacity", format!("100 * ({t} > 0 ? 1 : 0) * {stays}"))?;
                    b.link(lens, "opacity", format!("100 * {came} * {stays}"))?
                }
            }
            b.publish(c, &[("point", "Looks at")])?;
            b.publish(lens, &[("center", "Center"), ("size", "Size")])?;
            b.publish(big, &[("scale", "Enlargement")])?;
            b.publish(ring, &[("stroke_color", "Ring Colour"), ("stroke_width", "Ring Width")])?;
            b.publish(c, &[("a", "Comes after"), ("b", "Stays for")])?
        }
    }
    Ok(id)
}
fn list() -> Result<Value> {
    let mut out = vec![];
    for t in TYPES {
        let mut p = Project::default();
        let id = built(&mut p, t, "draw")?;
        let c = p.comp(id).context("comp")?;
        out.push(json!({"type": t, "name": c.name, "params": c.published_schema().defs.iter().map(|d| super::params::describe(c.published_schema(), d)).collect::<Vec<_>>()}))
    }
    Ok(json!({"types": out, "anim": ANIMS}))
}
/// Values by id on the published parameters of a composition.
fn give(set: &mut ParamSet, c: &Comp, v: &serde_json::Map<String, Value>, seq: &Sequence) -> Result<()> {
    let s = c.published_schema();
    for (k, v) in v {
        ensure!(s.def(k).is_some(), "'{}' has no parameter '{k}'. It has {}", c.name, s.defs.iter().map(|d| d.id).collect::<Vec<_>>().join(", "));
        value::set(set, s, k, v, None, Some(seq))?
    }
    Ok(())
}
/// A clip of a composition on the first free track above. `long`: how long it is when nothing is said.
pub(super) fn put(app: &App, a: &Args, p: &mut Project, seq: &Sequence, comp: Id, vals: &serde_json::Map<String, Value>, long: Option<Time>) -> Result<Value> {
    let dur = a.dur("dur", seq.rate)?.or(long);
    let c = p.comp(comp).context("comp")?.clone();
    let dur = dur.unwrap_or(if c.duration.0 > 0 { c.duration } else { Time::from_secs(LENGTH) });
    ensure!(dur.0 > 0, "dur must be longer than nothing, not {:.3} s", dur.secs());
    let track = a.track("track", seq)?;
    let at = a.time("at", app, seq)?.unwrap_or(app.playhead(seq));
    let spec = ed::SourceSpec { kind: ClipKind::Comp, comp, src_in: Some(Time::ZERO), src_out: Some(dur), name: Some(c.name.clone()), ..Default::default() };
    let mode = if track.is_some() { ed::PlaceMode::Overwrite } else { ed::PlaceMode::PlaceOnTop };
    let r = ed::place(p, seq.id, &spec, mode, at, track, None, None)?;
    let id = *r.video.first().context("nothing was placed")?;
    let mut set = p.clip_mut(seq.id, id)?.gen_params.clone();
    give(&mut set, &c, vals, seq)?;
    p.clip_mut(seq.id, id)?.gen_params = set;
    Ok(json!({"clip": cid(id), "comp": format!("comp:{comp}"), "params": format!("generator:{id}"), "start": time_json(seq, r.start), "end": time_json(seq, r.end)}))
}
pub(super) fn values(a: &Args) -> serde_json::Map<String, Value> {
    a.get("values").and_then(Value::as_object).cloned().unwrap_or_default()
}
fn generator(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "list" => return Ok(list()?.into()),
        "flight" => return super::flight::run(app, a),
        "spectrum" => return super::spectrum::run(app, c, a),
        "chapters" => return super::chapter_bar::run(app, a),
        _ => {}
    }
    let seq = app.seq(a)?;
    let pts = super::comp::points(a, a.bool("open") == Some(true))?;
    let kind = a.need("type")?;
    let mut vals = values(a);
    let anim = match vals.remove("anim") {
        None => "draw".to_string(),
        Some(v) => {
            let x = v.as_str().unwrap_or("").to_string();
            ensure!(kind.starts_with("callout."), "values.anim: a shape has none; its parameters take keyframes");
            ensure!(ANIMS.contains(&x.as_str()), "values.anim: {v} is none of {}", ANIMS.join(", "));
            x
        }
    };
    let clip = if kind == MAGNIFIER { Some(a.clip("clip", app, &seq)?) } else { None };
    super::comp::pictures(&seq, clip.as_slice())?;
    if let Some(c) = clip.and_then(|c| seq.clip(c)) {
        // at and dur are times of the clip: it comes so long after its beginning and stays so long
        if let Some(at) = a.time("at", app, &seq)? {
            ensure!(c.contains(at), "at: {} is not in {} '{}', which lies from {} to {}", tc(&seq, at), cid(c.id), c.name, tc(&seq, c.start), tc(&seq, c.end()));
            vals.insert("comes_after".into(), json!((at - c.life_run().0).secs()));
        }
        if let Some(d) = a.dur("dur", seq.rate)? {
            ensure!(d.0 > 0, "dur must be longer than nothing, not {:.3} s", d.secs());
            vals.insert("stays_for".into(), json!(d.secs()));
        }
    }
    ensure!(pts.is_none() || kind == "shape" && vals.get("type").and_then(Value::as_str) == Some("path"), "points are of a pen path: type=shape with values.type=path");
    let (r, info) = app.mutate(a, "Add graphic", |p| {
        let id = built(p, kind, &anim)?;
        if let Some(v) = &pts {
            let open = a.bool("open").unwrap_or(false);
            let s = VShape { open, ..VShape::new(p.new_id(), super::comp::outline(v.clone(), open)?) };
            ed::mutate_comp(p, id, |_, c| {
                let n = c.nodes.iter_mut().find(|n| n.kind == "shape").context("node")?;
                n.shapes = vec![Arc::new(s)];
                Ok(())
            })?
        }
        let Some(clip) = clip else { return put(app, a, p, &seq, id, &vals, None) };
        let e = on_clip(p, &seq, id, clip, &vals)?;
        Ok(json!({"clip": cid(clip), "fx": format!("fx:{e}"), "comp": format!("comp:{id}")}))
    })?;
    Ok(with(info, r).into())
}
/// A composition as the last effect of a clip.
fn on_clip(p: &mut Project, seq: &Sequence, comp: Id, clip: Id, vals: &serde_json::Map<String, Value>) -> Result<Id> {
    let c = p.comp(comp).context("comp")?.clone();
    let e = p.new_id();
    let mut fx = Effect { comp, ..Effect::new(e, "comp") };
    give(&mut fx.params, &c, vals, seq)?;
    p.clip_mut(seq.id, clip)?.fx.push(fx);
    Ok(e)
}
/// `fx op=add type=callout.magnifier`: the same as of any effect, on every clip that is named.
pub(super) fn magnify(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let mut clips = a.clips("clips", app, &seq)?;
    if let Some(t) = a.str("target") {
        match super::params::resolve(app, &seq, t)? {
            super::params::Target::Clip(c) => clips.push(c),
            _ => bail!("{MAGNIFIER} is an effect of clips, not of {t}"),
        }
    }
    ensure!(!clips.is_empty(), "give target or clips");
    super::comp::pictures(&seq, &clips)?;
    ensure!(a.str("domain") != Some("audio"), "{MAGNIFIER} is an effect of pictures");
    ensure!(a.get("index").is_none(), "index is not of {MAGNIFIER}: it is the last effect, reorder moves it");
    let vals = values(a);
    let (r, info) = app.mutate(a, "Effect add", |p| {
        clips
            .iter()
            .map(|c| {
                let id = built(p, MAGNIFIER, "draw")?;
                Ok(format!("fx:{}", on_clip(p, &seq, id, *c, &vals)?))
            })
            .collect::<Result<Vec<_>>>()
    })?;
    Ok(with(info, json!({"fx": r})).into())
}
/// A graphic or a template as the library shows it, in a project of its own: a clip of it, as long as it is.
pub fn shown(p: &mut Project, id: &str) -> Option<Clip> {
    let kind = as_source(id).ok()??;
    let made = made(p, &ed::SourceSpec { kind, generator: id.into(), ..Default::default() }).ok()?.into_owned();
    let dur = made.src_out.unwrap_or(Time::from_secs(LENGTH));
    let mut c = Clip { kind, comp: made.comp, dur, ..Default::default() };
    if let Some(t) = id.strip_prefix(TEMPLATE).and_then(|n| super::title_templates::named(n).ok()) {
        super::title_templates::dressed(p, &mut c, &t).ok()?
    }
    Some(c)
}

/// A template of the library as a generator: "template:Name".
pub(super) const TEMPLATE: &str = "template:";
/// A graphic, or a template, named as a generator (`place`, the library): the composition (the title) that it is. Others are what they are.
pub(super) fn made<'a>(p: &mut Project, s: &'a ed::SourceSpec) -> Result<std::borrow::Cow<'a, ed::SourceSpec>> {
    use super::title_templates as tt;
    let template = s.generator.strip_prefix(TEMPLATE).map(tt::named).transpose()?;
    if s.kind != ClipKind::Comp && template.is_none() || s.generator.is_empty() {
        return Ok(std::borrow::Cow::Borrowed(s));
    }
    let comp = match &template {
        Some(t) if tt::is_title(t) => {
            let whole = s.src_in.is_none() && s.src_out.is_none();
            let (src_in, src_out) = if whole { (Some(Time::ZERO), Some(tt::length(t))) } else { (s.src_in, s.src_out) };
            return Ok(std::borrow::Cow::Owned(ed::SourceSpec { generator: "basic".into(), src_in, src_out, ..s.clone() }));
        }
        Some(t) => tt::comp_of(p, t, &Default::default())?,
        None => built(p, &s.generator, "draw")?,
    };
    if let Some(name) = &s.name {
        ed::mutate_comp(p, comp, |_, c| {
            c.name = name.clone();
            Ok(())
        })?
    }
    let c = p.comp(comp).context("comp")?;
    let long = match &template {
        Some(t) => tt::length(t),
        None if c.duration.0 > 0 => c.duration,
        None => Time::from_secs(LENGTH),
    };
    let whole = s.src_in.is_none() && s.src_out.is_none();
    let (src_in, src_out) = if whole { (Some(Time::ZERO), Some(long)) } else { (s.src_in, s.src_out) };
    Ok(std::borrow::Cow::Owned(ed::SourceSpec { comp, generator: String::new(), name: Some(c.name.clone()), src_in, src_out, ..s.clone() }))
}
/// The same where nothing is done to the clip afterwards.
pub(super) fn filled<'a>(p: &mut Project, s: &'a ed::SourceSpec) -> Result<std::borrow::Cow<'a, ed::SourceSpec>> {
    ensure!(s.kind != ClipKind::Title || !s.generator.starts_with(TEMPLATE), "'{}' is a title as a template: place it", &s.generator[TEMPLATE.len()..]);
    made(p, s)
}
/// What a template is beside its composition, on the clip that was placed.
pub(super) fn dress(p: &mut Project, seq: Id, clip: Id, s: &ed::SourceSpec) -> Result<()> {
    match s.generator.strip_prefix(TEMPLATE) {
        Some(n) => super::title_templates::dress(p, seq, clip, &super::title_templates::named(n)?),
        None => Ok(()),
    }
}
/// Whether a generator is a graphic, and what it is as a clip; the magnifier is none.
pub(super) fn as_source(id: &str) -> Result<Option<ClipKind>> {
    if let Some(n) = id.strip_prefix(TEMPLATE) {
        let t = super::title_templates::named(n)?;
        return Ok(Some(if super::title_templates::is_title(&t) { ClipKind::Title } else { ClipKind::Comp }));
    }
    ensure!(id != MAGNIFIER, "{MAGNIFIER} is an effect of a clip: generator(op=add, type={MAGNIFIER}, clip)");
    Ok((graphics::graphic(id).is_some() || TYPES.contains(&id)).then_some(ClipKind::Comp))
}

// ------------------------------------------------------------------ masks of effects
/// The video effect an address names: (clip, effect).
pub(super) fn fx_of(seq: &Sequence, address: &str) -> Result<(Id, Id)> {
    let f: Id = address.strip_prefix("fx:").unwrap_or(address).parse().map_err(|_| anyhow!("'{address}' is not an effect; use fx:88"))?;
    let c = seq.video.iter().flat_map(|t| &t.clips).find(|c| c.fx.iter().any(|x| x.id == f)).with_context(|| format!("no video effect fx:{f} on a clip of timeline '{}'", seq.name))?;
    Ok((c.id, f))
}
/// `mask` op=add|set|delete|place|get: outlines in which an effect works.
pub(super) fn fx_mask(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let target = a.need("target")?;
    if let Ok(super::params::Target::Clip(id)) = super::params::resolve(app, &seq, target) {
        return clip_mask(app, a, &seq, id);
    }
    let of = fx_of(&seq, target);
    // of a track, of the timeline or of a group: in the time of the timeline
    let wide = target.strip_prefix("fx:").unwrap_or(target).parse::<Id>().ok().filter(|f| seq.picture_fx().chain(app.project().groups.iter().flat_map(|g| &g.fx)).any(|e| e.id == *f));
    let (clip, f) = match (of, wide) {
        (Ok((c, f)), _) => (Some(seq.clip(c).cloned().context("clip")?), f),
        (_, Some(f)) => (None, f),
        (Err(e), None) => return Err(e),
    };
    let at = match (a.time("at", app, &seq)?, &clip) {
        (Some(t), Some(c)) if pn_model::actor() != "person" => crate::there::within(&seq, c, t)?,
        (t, _) => t.unwrap_or(app.playhead(&seq)),
    };
    let at = clip.as_ref().map_or(at, |c| c.local_time(at));
    if a.op() == "get" {
        let p = app.project();
        let e = super::objects::find_fx(&p, &seq, f).context("fx")?;
        return Ok(json!({"fx": format!("fx:{f}"), "shapes": e.masks, "place": e.mask_params.to_view(schemas::window(), None)}).into());
    }
    let (r, info) = app.mutate(a, "Mask of effect", |p| {
        let new = p.new_id();
        let mut done = None;
        super::params::with_fx(p, seq.id, f, |l, i| done = Some(change_mask(a, &seq, &mut l[i], new, at)))?;
        done.context("the effect is gone")?
    })?;
    let mut out = with(info, r);
    out["fx"] = json!(format!("fx:{f}"));
    Ok(out.into())
}
/// Outlines of a clip: those of its effect `mask`, which is made with the first one and goes with the last one.
fn clip_mask(app: &App, a: &Args, seq: &Sequence, id: Id) -> Result<Out> {
    let (track, _, c) = seq.find(id).context("clip")?;
    ensure!(track.kind == TrackKind::Video, "{} '{}' is sound: an outline is of a picture", cid(id), c.name);
    let c = c.clone();
    let mine = c.fx.iter().find(|e| e.kind == "mask").map(|e| e.id);
    let at = match a.time("at", app, seq)? {
        Some(t) if pn_model::actor() != "person" => crate::there::within(seq, &c, t)?,
        t => t.unwrap_or(app.playhead(seq)),
    };
    let at = c.local_time(at);
    let view = |f: Id, e: &Effect| json!({"clip": cid(id), "fx": format!("fx:{f}"), "shapes": e.masks, "place": e.mask_params.to_view(schemas::window(), None)});
    if a.op() == "get" {
        return Ok(match c.fx.iter().find(|e| e.kind == "mask") {
            Some(e) => view(e.id, e).into(),
            None => json!({"clip": cid(id), "shapes": []}).into(),
        });
    }
    ensure!(a.op() == "add" || mine.is_some(), "{} '{}' has no outline: mask(op=add, target={}) makes one", cid(id), c.name, cid(id));
    let (r, info) = app.mutate(a, "Mask of clip", |p| {
        let (new, made) = (p.new_id(), p.new_id());
        let c = p.clip_mut(seq.id, id)?;
        let f = match mine {
            Some(f) => f,
            None => {
                c.fx.push(Effect::new(made, "mask"));
                made
            }
        };
        let e = c.fx.iter_mut().find(|e| e.id == f).context("the effect is gone")?;
        let mut r = change_mask(a, seq, e, new, at)?;
        if e.masks.is_empty() {
            c.fx.retain(|e| e.id != f);
        } else {
            r["fx"] = json!(format!("fx:{f}"));
        }
        Ok(r)
    })?;
    Ok(with(info, r).into())
}
/// One change of the outlines of an effect; `new`: the number of one that is added.
fn change_mask(a: &Args, seq: &Sequence, e: &mut Effect, new: Id, at: Time) -> Result<Value> {
    let f = e.id;
    // what turned and enlarged them goes on doing so about the same place
    if a.op() == "add" && !e.masks.is_empty() || a.op() == "delete" || a.get("points").is_some() || a.get("enabled").is_some() {
        e.keep_outlines()?
    }
    match a.op() {
        "add" => {
            let open = a.bool("open").unwrap_or(false);
            ensure!(!open, "a mask has an inside: its outline is closed");
            let pts = match a.str("shape").unwrap_or("path") {
                "ellipse" => vector::ellipse([0.5, 0.5], [0.2, 0.2]),
                "rectangle" => vector::rectangle([0.5, 0.5], [0.2, 0.2]),
                "path" => super::comp::outline(super::comp::points(a, false)?.context("'points' is required")?, false)?,
                s => bail!("shape must be ellipse, rectangle, path or face, not '{s}'"),
            };
            let mut s = VShape { op: op_with(a)?.unwrap_or_default(), ..VShape::new(new, pts) };
            super::comp::apply_shape(&mut s, a)?;
            wider(&mut s, a, at)?;
            e.masks.push(Arc::new(s));
            Ok(json!({"shape": new}))
        }
        "place" => {
            let s = schemas::window();
            ensure!(!values(a).is_empty(), "values is required: track_pos, track_scale, track_rotation, opacity");
            for (k, v) in &values(a) {
                ensure!(matches!(k.as_str(), "track_pos" | "track_scale" | "track_rotation" | "opacity"), "outlines are moved as a whole by track_pos, track_scale and track_rotation, and count by opacity, not '{k}'");
                let key = a.bool("key").unwrap_or(false);
                if key {
                    let now = e.mask_params.value(s, k, at);
                    e.mask_params.add_key(s, k, Keyframe::vec(at, now))?
                }
                value::set(&mut e.mask_params, s, k, v, key.then_some(at), Some(seq))?
            }
            Ok(json!({}))
        }
        op => {
            let id: Id = a.str("shape").and_then(|s| s.parse().ok()).context("'shape' is the id of an outline")?;
            let i = e.masks.iter().position(|s| s.id == id).with_context(|| format!("fx:{f} has no outline {id}"))?;
            if op == "delete" {
                e.masks.remove(i);
                if e.masks.is_empty() {
                    e.mask_params = ParamSet::default()
                }
                return Ok(json!({}));
            }
            let s = Arc::make_mut(&mut e.masks[i]);
            if let Some(pts) = super::comp::points(a, false)? {
                let pts = super::comp::outline(pts, false)?;
                s.set_at(at, pts, a.bool("key").unwrap_or(false) || s.animated())
            }
            s.op = op_with(a)?.unwrap_or(s.op);
            super::comp::apply_shape(s, a)?;
            wider(s, a, at)?;
            Ok(json!({"shape": id}))
        }
    }
}
/// How much wider than its points an outline is, from now on or as a keyed state.
fn wider(s: &mut VShape, a: &Args, at: Time) -> Result<()> {
    let Some(x) = a.f64("expand") else { return Ok(()) };
    let most = vector::EXPAND as f64;
    ensure!(x.is_finite() && x.abs() <= most, "expand is out of range: -{most} to {most} px@1080 (below 0 narrower)");
    s.set_expand(at, x as f32, a.bool("key").unwrap_or(false));
    Ok(())
}
fn op_with(a: &Args) -> Result<Option<pn_model::vector::ShapeOp>> {
    Ok(a.str("op_with").map(|s| serde_json::from_value(json!(s))).transpose()?)
}
