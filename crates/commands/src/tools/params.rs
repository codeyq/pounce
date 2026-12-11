use super::*;
use pn_model::edit as ed;
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "param_get", title: "Read parameters", zh: "读取参数", core: true, ro: true, destr: false, idem: true, ops: &[],
            desc: "Read parameters of any object. target: clip:12 (transform/composite + audio; own: name, label, speed, fades, ...), node:12/3 (node 3 of clip 12; node:12/1 = first corrector when ids are unknown use grade(op=get)), fx:88, title:12, generator:12, transition:12.head|12.tail, window:5, track:A1 (channel strip), track:S1 (style of its subtitles), bus:B1, send:34, group:7, master, media:7, job:5 (render job, job:0 = draft), project, timeline:3, marker:9, bin:2, still:4; or the address of one parameter: clip:12.opacity, node:12/3.gain[0], project.working. Returns non-default values; all=true returns every parameter with its range, unit and default (a track has 9 kB of them: params=[ids] picks some). at evaluates animated parameters. why=true explains where each value comes from.",
            schema: || req(obj(json!({"target": st("Address of an object or of one parameter."), "params": strs("Only these parameter ids."), "all": boolean("Include defaults and ranges."), "why": boolean("Explain where the values come from."), "at": time_s(), "timeline": tl_s()})), &["target"]), run: get }.into(),
        D { name: "param_set", title: "Set parameters", zh: "设置参数", core: true, ro: false, destr: false, idem: true, ops: &[],
            desc: "Set parameters on one or many targets (same addresses as param_get; targets may also be a clip selector for clip transforms/audio). values: {\"position\":[100,0], \"opacity\":50, \"zoom\":1.2, \"volume\":-6, \"exposure\":0.7, \"gain\":[1.05,1,0.95,1], \"blend\":\"screen\", \"fade_in\":\"12f\"}. Relative: {\"exposure\":{\"add\":0.3}} or {\"mul\":1.1}; printer points of a node: {\"offset\":{\"points\":[1,0,-2,0]}} (red, green, blue, all; or one number for all; a point is 0.025 of density, a twelfth of a stop). null resets. {\"keys\":[{\"t\":0,\"v\":0,\"interp\":\"bezier\"}]} animates; t counts seconds from the head of the clip as it was placed, {\"at\":\"clip:12.start\"} instead of t is a time on the timeline; keys outside of what the clip shows are reported. at sets a key of a parameter that has keys (one without is refused: keyframe op=add sets the first). [100,null] leaves a component as it is; components have names: {\"gain\":{\"master\":1.2}}, {\"position\":{\"y\":40}} (one number sets both parts of a pair, so zoom and scale grow in both directions - in keys, presets and recipes too, and from a link that makes one number - and is refused for colours). speed is a factor (2 = twice as fast). contrast and saturation of a node: -100..700, 0 = as it is, -100 = none. Values outside of a range are brought into it and listed under clamped. {\"enabled\":false} takes a parameter out of the result (its default is used, the value is kept). Numbers may carry their unit (\"-6 dB\", \"150 %\"). Own properties of every kind are parameters too: clip name, label, note, speed, reverse, fade_in, fade_out, channel_mode; media name, rating, keywords, note, color_space, range, exposure, mode, lut, look; project working, output, drt, rate, size; timeline size, rate, start_timecode; track locked, solo, label; marker name, note, time; transition type, duration, align, enabled. Title text via target title:12 values {text,size,color:\"#ff9d33\",...}.",
            schema: || req(obj(json!({"target": st("Object address."), "targets": strs("Several addresses or clip selectors."), "values": free("Parameter id -> value."), "at": time_s(), "merge": boolean("Key repeats: joins the same change of the last second in one undo step."), "timeline": tl_s()})), &["values"]), run: set }.into(),
        D { name: "keyframe", title: "Keyframes", zh: "关键帧", core: false, ro: false, destr: true, idem: false, ops: &["add", "remove", "clear", "list", "move", "ease", "loop", "smooth", "edit", "scale", "reverse", "sheet", "separate", "join", "auto", "record", "policy", "expression", "modifier", "measure"],
            desc: "Keyframes of one parameter, or of a whole node. op=add(target, param, at, value, interp? linear|hold|bezier|spline|path|bounce|elastic|spring, ease? [x1,y1,x2,y2], handles? {out, in}, preset?) ; remove(at) ; clear ; without param add, remove and clear are of everything that is set in a node (target node:12/3): its values, curves (curve_shape) and windows, one step ; the curves of a node (param curve_shape) and the points of a window (param shape) have keys that hold what is there ; list ; move(at, to) ; ease(at, interp, ease, handles, or preset: back, bounce, elastic, spring and ease with _in, _out, _in_out) ; loop(mode loop|ping_pong|relative|stay, side? before|after|both) repeats them outside of their range ; smooth(at? or all keys, path?) smooth tangents. spline = a free curve per component: handles.out and handles.in are offsets in value units from this key and from the next one, ease x1 and x2 their shares of the time; path = a place moves along a curve with these handles, ease is the progress along it. Times are timeline times inside the clip. edit(edits:[{target, param, at, to?, v?, interp?, ease?, preset?, handles?, enabled?, remove?, copy?, add?}]) changes many keyframes of any parameters at once: every one is found at its time before any of them moves; copy leaves the original, add makes a new one, a null component of v stays. scale(edits:[{target, param, at}], factor, around? start|end|middle|time) brings these keyframes closer together or further apart, on frames. reverse(edits:[{target, param, at}]) plays what lies between the first and the last of them backwards, every parameter for itself; reverse(target, param) all of it. sheet(target, or targets; from?, to?) a table: a row for every moment that has a keyframe, a column for every parameter that is animated, what each of them is there and whether it has a keyframe. separate(target, param) gives every axis of a vector keyframes of its own: each is then a parameter by its name (position_x, position_y: param of every other op here; colours _r _g _b _a, crop _left ...), nothing about the value changes ; join(target, param) one list for all of them again, at all of their times (straight: between how many the axes did not go alike and are straight now). auto(on?) the mode in which a value that is set at a time (param_set with at; a person's hand at the playhead) sets a keyframe there, also the first one, of pictures, titles, effects, nodes and windows; without on: whether it is on. record(target, param, points: [[seconds, value], ...], tolerance?) a move that was played: the fewest keyframes whose lines stay within the tolerance of every point (default half a pixel, a tenth of a degree, a thousandth of the slider), in place of those between its first and last point. ; policy(target: a clip or several, mode: content (they stay on what they were set on, the usual), edges (as far from the edges of the clip), stretch (on the same part of it)) what all keyframes of a clip do when it is trimmed or gets another speed; those that come to lie outside of it are kept. expression(target, param, expr) the value is made by a formula from now on, its own value and keyframes stay (value in the formula): 50 + 20 * sin(time * 3), @clip:14.opacity / 2, 100 - 60 * @A1.level; without expr what stands there and makes; remove=true takes it away ; check=true only the value (link op=help: the language, op=list: all of them). modifier(target, param, type, params?) puts a modifier behind the value or the formula: shake, perturb, random (with a seed), follow another parameter, stretch the animation, audio level, beat, midi (file: a MIDI file); index with params changes one, with remove=true takes it away; without type and index the kinds with their arguments and those that are there. measure(target?) how loud recordings are and where their beats are, which formulas follow (done by itself when a formula is set; again after other sound came).",
            schema: || obj(json!({"target": st("Object address (see param_get)."), "targets": strs("sheet: several objects."), "from": time_s(), "param": st("Parameter id."), "edits": objs("op=edit: changes of single keyframes; op=scale: which."), "factor": num("scale: 2 = twice as far apart."), "around": st("scale: what stays, start (the first of them, default), end, middle, or a time."), "at": time_s(), "to": time_s(), "value": json!({"description": "The value as param_set takes it: number, [numbers], text, or named components.", "type": ["number", "array", "string", "boolean", "object"]}), "v": num("Same as value (older name)."), "vec": nums("Same as value (older name)."), "interp": en(INTERPS, "Interpolation of the segment after the key."), "ease": nums("Bezier handles x1,y1,x2,y2."), "preset": en(&pn_model::curves::PRESETS, "Ease by name."), "mode": en(&["loop", "ping_pong", "relative", "stay", "content", "edges", "stretch"], "loop: the first four; policy: the others."), "side": en(&["before", "after", "both"], "op=loop: where (default both)."), "handles": free("Handles in value units: {out: number or [numbers], in: ...}."), "path": boolean("smooth: one curve in the picture (positions) instead of one over time per component."), "on": boolean("auto: on or off."), "expr": st("expression: the formula, e.g. 50 + 20 * sin(time) | shake(5)."), "type": en(&["shake", "perturb", "random", "follow", "stretch", "audio", "beat", "midi"], "modifier: which is added."), "params": free("modifier: its arguments: {amount: 10, seed: 3, source: \"@A1\"}; numbers, formulas, null for the default."), "index": int("modifier: which one of the parameter, from 0."), "remove": boolean("expression, modifier: take it away."), "check": boolean("expression, modifier: only what it would make."), "file": st("modifier type=midi: a MIDI file."), "points": json!({"type": "array", "items": {"type": "array"}, "description": "record: [seconds of the timeline, value], as it was seen."}), "tolerance": num("record: how far the keyframes may be from the points, in the unit of the parameter."), "timeline": tl_s()})), run: keyframe }.into(),
        D { name: "fx", title: "Effects", zh: "特效", core: false, ro: false, destr: true, idem: false, ops: &["add", "remove", "enable", "disable", "reorder", "move", "copy", "reset", "list", "clear", "pip", "collage", "measure", "sample", "stamp", "dead_pixels", "repair", "graphic", "install", "uninstall", "review", "seal", "new"],
            desc: "Video and audio effects on clips, tracks, the whole picture of a timeline (target=timeline), grade groups (target=group:5: all its clips, after their own) or the master. Effects of a video track work on what the track shows, those of the timeline on everything below an adjustment clip would; their keyframes are in timeline time. op=list(target) or list without target = available effects with parameters (filter with text) ; add(target clip:12 / track:A1 / track:V1 / timeline / group:5 / bus:B1 / master or clips selector, type, or own:<n> a preset of library (one effect or a whole stack), values?, index?) ; remove(fx or fxs) ; enable/disable(fx or fxs) ; reorder(fx, index) ; move(fx or fxs, target, index?) to another clip, track or the master ; copy(fx or fxs, target, index?) ; reset(fx or fxs) parameters ; clear(target) ; pip(clips, values: anchor bottom_right.., width 30 % of the frame, margin 4 % of its height, ratio?, and the look: shape rectangle|rounded|ellipse|polygon|star|heart, radius, border and color, shadow, anim none|fade|pop|slide, anim_dur) puts pictures small over others ; collage(clips in order, values: layout \"2x2\" or auto, spacing, margin px at 1080 lines, sync, stagger s, and the look) puts each into a tile, on tracks of their own from the same moment to the end of the shortest ; measure(fx, fxs, target or clips) what is bright where a glow, halation or light_rays of a clip stands: its threshold, when it is not set, is then the smaller of the usual one and 0.75 x that; stored, and measured again after a regrade (reset forgets it) ; sample(fx of a chroma_key, at?, points?: one place or two corners, 0..1 of the frame) sets its colour to that of the screen as the key sees it; without points the green or blue along the edges of the frame ; stamp(fx of a dust, at?, points, radius?, erase?) marks of the frame at at that are mended from the frames beside it ; dead_pixels(fx of a dead_pixels) finds the pixels of the sensor that are wrong in every frame ; repair(target: clip or fx of a repair_frame, at?, to?, by?=between|before|after|blend, erase?) replaces frames by what the good ones beside them say ; graphic(fx of a surface or sky, source: media:7, comp:5 or none) what lies on the surface, or stands behind. remove, patch work in outlines (mask op=add, motion_track op=node); sky, face, face_age, relight, remove of people or things want mask(op=make) first; face_age (apparent age of each face found, face_1..face_4) wants a network for it on this Mac (model op=install; the project takes the first in the same step), and where it is new to a clip the answer has a notice for the person. Set parameters later with param_set target fx:<id>. Plug-ins of pictures (effects, also of grade nodes as fx, transitions, generators; type plug:<id>@<major>): install(path: a folder with plugin.json and kernels in a part of the Metal shading language, or one .metal file; follow=true: what is changed there is seen at once; overwrite; password of a sealed one) puts one into the library ; list(type) all that one is ; uninstall(type) ; review(type, hash) is for the person at this Mac: until then one is kept, not compiled and not drawn ; add(target, type=shader, path) installs a shader and adds it ; seal(path, to, password) a copy whose kernels only the password opens ; new(to, kind?, name?) a folder to begin with.",
            schema: || obj(json!({"target": st("clip:12, track:V1, timeline, group:5, master."), "clips": clips_s(), "type": st("Effect id, e.g. gaussian_blur, film_grain, compressor."), "domain": en(&["video", "audio"], "For ids that exist as both (noise_reduction); by the target when left out."), "values": free("Initial parameters."), "fx": st("Effect id fx:88."), "fxs": strs("Several effects."), "index": int("New position."), "text": st("Filter for list."), "at": time_s(), "points": json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}}, "description": "sample: [[x, y]] or two corners of a field, 0..1 of the frame."}), "path": st("Plug-in: a folder, or a .metal file. add with type=template: the file of one."), "follow": boolean("What is changed at path later is seen at once; with review: whatever is written there is reviewed."), "overwrite": boolean("Also in the place of a newer one, or of one that projects could not be brought from."), "password": secret("Of a sealed plug-in; kept nowhere."), "hash": st("review: of what was read."), "to": st("seal, new: folder that is made. repair: where the frames end."), "media": free("add of a template: what its loaders show, {\"<node or name>\": \"media:7\"}."), "source": st("graphic: media:7, comp:5, or none."), "radius": num("stamp: of the height of the frame (default 0.012)."), "erase": boolean("stamp, repair: takes away."), "by": en(&["between", "before", "after", "blend"], "repair: what the frames are made from."), "kind": en(&["effect", "transition", "generator"], "new: what it becomes (default effect)."), "name": st("new: what it is called."), "timeline": tl_s()})), run: fx }.into(),
        super::transitions::tool(),
        D { name: "title", title: "Titles", zh: "标题", core: false, ro: false, destr: false, idem: false, ops: &["add", "set", "presets", "fonts", "get", "style", "ruby", "replace", "check", "fit", "animations", "watermark", "burnin", "template_save", "template_apply", "template_list", "template_update", "template_import", "from_csv", "from_clips", "data", "data_update", "data_release", "slots", "override", "font_set", "words", "introduce", "behind"],
            desc: super::titles::DESC, schema: super::titles::schema, run: title }.into(),
    ]
}
/// What an address points at.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Clip(Id),
    Node(Id, Id),
    Fx(Id),
    Title(Id),
    Generator(Id),
    Transition(Id, bool),
    Window(Id),
    Track(Id),
    Master,
    Bus(Id),
    Send(Id),
    /// A fader group.
    Vca(Id),
    Media(Id),
    Project,
    Timeline(Id),
    Marker(Id),
    Bin(Id),
    Still(Id),
    /// A render job, 0 = the draft.
    Job(Id),
    Comp(Id),
    /// A node of a composition or of one of its groups.
    CompNode(Id, Id),
    /// A grade group, where its effects are meant.
    Group(Id),
    /// What a clip, or a timeline, has for a target.
    Trim(Id, String),
}
/// The timeline of a call; render jobs, media items and the project do not need one.
pub(super) fn seq_for(app: &App, a: &Args) -> Result<SequenceRef> {
    let free = |t: &str| ["job:", "project", "media:", "bin:", "still:", "comp:"].iter().any(|k| t.starts_with(k));
    let timeless = a.str("target").into_iter().map(String::from).chain(a.strings("targets")).all(|t| free(&t));
    match app.seq(a) {
        Err(_) if timeless => Ok(Default::default()),
        r => r,
    }
}
/// "clip:12.opacity" → ("clip:12", "opacity", None), "node:12/3.gain[0]" → ("node:12/3", "gain", Some(0)), "transition:12.head" → no parameter.
pub fn split_param(s: &str) -> (String, Option<String>, Option<usize>) {
    let (kind, rest) = s.split_once(':').unwrap_or(("", s));
    let mut parts: Vec<&str> = rest.split('.').collect();
    let mut n = 1;
    if matches!(kind, "transition" | "clip") && parts.len() > 1 && matches!(parts[1], "head" | "tail") {
        // clip:12.head.transition is the long form of transition:12.head
        if kind == "clip" && parts.get(2) == Some(&"transition") {
            parts.remove(2);
            let (t, p, c) = split_param(&format!("transition:{}", parts.join(".")));
            return (t, p, c);
        }
        n = if kind == "transition" { 2 } else { 1 };
    }
    if parts.len() <= n || is_number(rest) {
        return (s.to_string(), None, None);
    }
    let head = parts[..n].join(".");
    let param = parts[n..].join(".");
    let target = if kind.is_empty() { head } else { format!("{kind}:{head}") };
    match param.split_once('[') {
        Some((p, i)) => (target, Some(p.to_string()), i.trim_end_matches(']').parse().ok()),
        None => (target, Some(param), None),
    }
}
fn is_number(s: &str) -> bool {
    s.parse::<f64>().is_ok()
}
pub fn resolve(app: &App, seq: &Sequence, s: &str) -> Result<Target> {
    if s == "master" {
        return Ok(Target::Master);
    }
    if is_track_label(s) {
        return Ok(Target::Track(track_of(&json!(s), seq)?));
    }
    if super::mixer::is_bus_label(s) {
        return Ok(Target::Bus(super::mixer::bus_of(s, seq)?));
    }
    let (k, v) = s.split_once(':').unwrap_or(("clip", s));
    let p = app.project();
    if s == "timeline" {
        return Ok(Target::Timeline(seq.id));
    }
    let id = |what: &str, ok: &dyn Fn(Id) -> bool| -> Result<Id> {
        let i = parse_id(v).with_context(|| format!("bad {what} id in '{s}'"))?;
        ensure!(ok(i), "no {what}:{i}");
        Ok(i)
    };
    Ok(match k {
        "project" => Target::Project,
        _ if s == "project" => Target::Project,
        "timeline" if v.is_empty() || v == "active" => Target::Timeline(seq.id),
        "timeline" => Target::Timeline(id("timeline", &|i| p.sequences.contains_key(&i))?),
        "marker" => Target::Marker(id("marker", &|i| pn_model::edit::marker(&seq, i).is_some())?),
        "bin" => Target::Bin(id("bin", &|i| p.bins.iter().any(|b| b.id == i))?),
        "trim" => {
            let (c, t) = v.split_once('/').unwrap_or((v, &seq.target));
            let i = parse_id(c).with_context(|| format!("'{s}': use trim:<clip>/<target>, or trim:<timeline>/<target>"))?;
            ensure!(i == seq.id || seq.clip(i).is_some(), no_clip(&p, seq, i));
            super::trims::is_one(&p, t)?;
            Target::Trim(i, t.into())
        }
        "still" => Target::Still(id("still", &|i| p.stills.iter().any(|b| b.id == i))?),
        "clip" => {
            let id = parse_id(v).with_context(|| format!("'{s}' names nothing here. {ADDRESSES}"))?;
            if seq.clip(id).is_none() {
                return Err(no_clip(&p, seq, id));
            }
            Target::Clip(id)
        }
        "node" => {
            let (c, n) = v.split_once('/').with_context(|| format!("'{s}': use node:<clip>/<node>"))?;
            let cid = parse_id(c).context("bad clip id")?;
            let nid = parse_id(n).context("bad node id")?;
            let Some(clip) = seq.clip(cid) else {
                // nodes of the timeline's own grade and of groups
                let p = app.project();
                let line = p.seq(cid).map(|s| s.grade.iter().collect::<Vec<_>>());
                let graphs = line.or_else(|| p.groups.iter().find(|g| g.id == cid).map(|g| g.pre.iter().chain(&g.post).collect()));
                let graphs = graphs.ok_or_else(|| no_clip(&p, seq, cid))?;
                if graphs.is_empty() && nid == 1 && p.sequences.contains_key(&cid) {
                    // the first change makes the timeline's grade, as for clips
                    return Ok(Target::Node(cid, 0));
                }
                // by number, as in clips, where there is one graph
                if let (Some(g), true) = (graphs.first(), p.sequences.contains_key(&cid)) {
                    if let Some(n) = g.nodes.get(nid as usize - 1).filter(|_| g.node(nid).is_none()) {
                        return Ok(Target::Node(cid, n.id));
                    }
                }
                ensure!(
                    graphs.iter().any(|g| g.node(nid).is_some()),
                    "there is no node {nid} in it; nodes: {}",
                    graphs.iter().flat_map(|g| &g.nodes).map(|n| n.id.to_string()).collect::<Vec<_>>().join(", ")
                );
                return Ok(Target::Node(cid, nid));
            };
            match &clip.grade {
                Some(g) => {
                    let id = if g.node(nid).is_some() {
                        nid
                    } else {
                        g.nodes.get(nid as usize - 1).map(|x| x.id).with_context(|| {
                            format!(
                                "clip:{cid} has no node {nid}; nodes: {}",
                                g.nodes.iter().map(|n| n.id.to_string()).collect::<Vec<_>>().join(", ")
                            )
                        })?
                    };
                    Target::Node(cid, id)
                }
                None => {
                    ensure!(nid == 1, "clip:{cid} has no grade yet; node:{cid}/1 creates one");
                    Target::Node(cid, 0)
                }
            }
        }
        "fx" => Target::Fx(parse_id(v).context("bad fx id")?),
        "title" => Target::Title(parse_id(v).context("bad clip id")?),
        "generator" => Target::Generator(parse_id(v).context("bad clip id")?),
        "transition" => {
            let (c, e) = v.split_once('.').unwrap_or((v, "head"));
            Target::Transition(parse_id(c).context("bad clip id")?, e != "tail")
        }
        "window" | "mask" => Target::Window(parse_id(v).context("bad window id")?),
        "track" => Target::Track(track_of(&json!(v), seq)?),
        "bus" => Target::Bus(super::mixer::bus_of(v, seq)?),
        "group" => Target::Vca(super::mixer::group_of(v, seq)?),
        "send" => Target::Send(id("send", &|i| super::mixer::send_owner(seq, i).is_some())?),
        "media" => {
            let i = parse_id(v).context("bad media id")?;
            crate::there::media(&p, &[i])?;
            Target::Media(i)
        }
        "comp" => {
            let (c, n) = v.split_once('/').map_or((v, None), |(c, n)| (c, Some(n)));
            let cid = parse_id(c).with_context(|| format!("bad composition id in '{s}'"))?;
            let g = p.comp(cid).with_context(|| format!("no comp:{cid}"))?;
            match n {
                None => Target::Comp(cid),
                Some(n) => {
                    let n = parse_id(n).with_context(|| format!("bad node id in '{s}'"))?;
                    let ids = || g.all_nodes().iter().map(|n| n.id.to_string()).collect::<Vec<_>>().join(", ");
                    ensure!(g.find(n).is_some(), "comp:{cid} has no node {n}; nodes: {}", ids());
                    Target::CompNode(cid, n)
                }
            }
        }
        "job" => {
            let id = super::render::job_id(&json!(s)).with_context(|| format!("bad job id in '{s}'"))?;
            ensure!(id == 0 || app.project().queue.iter().any(|j| j.id == id), "no job:{id} in the queue");
            Target::Job(id)
        }
        _ if s == "master" || k == "master" => Target::Master,
        _ if is_track_label(s) => Target::Track(track_of(&json!(s), seq)?),
        _ => {
            let id = parse_id(s).filter(|i| seq.clip(*i).is_some());
            match id {
                Some(i) => Target::Clip(i),
                None => {
                    let _ = app;
                    bail!("unknown target '{s}'. {ADDRESSES}")
                }
            }
        }
    })
}
const ADDRESSES: &str = "Use clip:12, node:12/1, fx:88, title:12, generator:12, transition:12.head, window:5, track:A1, bus:B1, send:34, group:7, master, media:7, job:5, project, timeline:3, marker:9, bin:2, still:4, comp:5/7, trim:12/HDR";
type SchemaRef = &'static ParamSchema;
/// Visit the ParamSet(s) behind a target. Clip has two (video, audio).
/// A copy of the project to read the parameters of an object from: a locked track is no reason not to look at its grades.
pub(crate) fn to_read(p: &Project, sid: Id, t: &Target) -> Project {
    let mut p = p.clone();
    if let (Target::Node(..) | Target::Window(_), Ok(s)) = (t, p.seq_mut(sid)) {
        let locked: Vec<Id> = s.tracks().filter(|t| t.locked).map(|t| t.id).collect();
        for t in locked {
            if let Some(t) = s.track_mut(t) {
                t.locked = false
            }
        }
    }
    p
}
/// The same of one parameter: where that is the name of an axis (`position_x`), `f` has the axis, as a parameter in a table of its own.
pub(crate) fn with_axis<R>(p: &mut Project, sid: Id, t: &Target, param: &str, mut f: impl FnMut(&mut ParamSet, SchemaRef) -> Result<R>) -> Result<Vec<R>> {
    with_sets(p, sid, t, |ps, s| match pn_model::params::axis_of(s, param) {
        None => f(ps, s),
        Some((i, c)) => {
            let id = s.defs[i].id;
            let (mut one, table) = ps.axis(s, i, c).with_context(|| {
                if ps.animated(id) { format!("{param}: the axes of {id} have one list of keyframes; keyframe(op=separate, target, param=\"{id}\") gives every one its own") } else { format!("{param}: {id} has no keyframes: keyframe(op=add) sets the first one, op=separate gives every axis its own") }
            })?;
            let r = f(&mut one, table)?;
            ps.put_axis(s, i, c, &one)?;
            Ok(r)
        }
    })
}
/// What is said of the components of a vector, of one of them.
fn axis_json(v: &Value, c: usize) -> Value {
    match v {
        Value::Array(a) => a.get(c).cloned().unwrap_or(Value::Null),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), axis_json(x, c))).collect()),
        v => v.clone(),
    }
}
pub(crate) fn with_sets<R>(p: &mut Project, sid: Id, t: &Target, mut f: impl FnMut(&mut ParamSet, SchemaRef) -> Result<R>) -> Result<Vec<R>> {
    Ok(match t {
        Target::Clip(c) => {
            let k = p.seq(sid).and_then(|s| s.find(*c)).map(|f| f.0.kind).context("no such clip")?;
            let c = p.clip_mut(sid, *c)?;
            if k == TrackKind::Audio {
                vec![f(&mut c.audio, schemas::clip_audio())?]
            } else {
                vec![f(&mut c.video, schemas::clip_video())?, f(&mut c.audio, schemas::clip_audio())?]
            }
        }
        Target::Node(c, n) => {
            let (r, matte) = ed::mutate_graph(p, sid, *c, *n, |g| {
                let id = if *n == 0 { g.nodes.first().map(|n| n.id).unwrap_or(0) } else { *n };
                let node = crate::there::node(g, id)?;
                let s = node.schema();
                let was = node.params.text(pn_model::mattes::MATTE).to_string();
                let r = f(&mut node.params, s)?;
                let is = node.params.text(pn_model::mattes::MATTE).trim().to_string();
                Ok((r, Some(is).filter(|x| !x.is_empty() && *x != was)))
            })?;
            if let Some(m) = matte {
                super::color::no_matte(p, sid, *c, &m)?;
            }
            vec![r]
        }
        Target::Title(c) => {
            let c = p.clip_mut(sid, *c)?;
            ensure!(c.kind == ClipKind::Title, "clip:{} is not a title", c.id);
            let before = (!c.runs.is_empty()).then(|| c.gen_params.text("text").to_string());
            let anim = |c: &Clip| ["anim_in", "anim_out", "roll"].map(|i| c.gen_params.float(schemas::title(), i, c.key_origin));
            let had = anim(c);
            let r = f(&mut c.gen_params, schemas::title())?;
            // of a part of a title: what is chosen now begins or ends here, with it
            let has = anim(c);
            if has[0] != had[0] || has[2] != had[2] {
                c.life.before = Time::ZERO
            }
            if has[1] != had[1] || has[2] != had[2] {
                c.life.after = Time::ZERO
            }
            if let Some(b) = before {
                c.runs = pn_model::rich::follow(&c.runs, &b, c.gen_params.text("text"))
            }
            vec![r]
        }
        Target::Generator(c) => {
            let s = p.seq(sid).and_then(|s| s.clip(*c)).and_then(|c| pn_model::links::own_schema(p, c)).context("not a generator clip")?;
            let c = p.clip_mut(sid, *c)?;
            vec![f(&mut c.gen_params, s)?]
        }
        Target::CompNode(c, n) => vec![ed::mutate_comp(p, *c, |_, g| {
            let node = g.find_mut(*n).with_context(|| format!("there is no node {n}"))?;
            let s = node.schema().with_context(|| format!("this version does not know nodes of type '{}'", node.kind))?;
            f(&mut node.params, s)
        })?],
        Target::Transition(c, head) => {
            let s = p.seq(sid).and_then(|s| s.clip(*c)).and_then(|c| if *head { c.head.as_ref() } else { c.tail.as_ref() }).context("no transition on that edge")?;
            let s = pn_model::transition::schema(p, s).context("unknown transition type")?;
            let c = p.clip_mut(sid, *c)?;
            let t = if *head { c.head.as_mut() } else { c.tail.as_mut() }.context("no transition on that edge")?;
            vec![f(&mut t.params, s)?]
        }
        Target::Track(t) => {
            let x = p.track_mut(sid, *t)?;
            if x.kind != TrackKind::Subtitle {
                return Ok(vec![f(&mut x.audio, schemas::track_audio())?]);
            }
            // (nothing is heard of it: its parameters are the style of its captions)
            let moved = x.style.any_animated();
            let r = f(&mut x.style, schemas::title())?;
            ensure!(moved || !x.style.any_animated(), "the style of a subtitle track is that of all its subtitles, so it has no keyframes and no links: one subtitle has them (title:12)");
            ensure!(x.style.text("text").is_empty(), "text: every subtitle has its own (title:12), the track has none");
            vec![r]
        }
        Target::Master => vec![f(&mut p.seq_mut(sid)?.master, schemas::track_audio())?],
        Target::Bus(b) => vec![f(&mut p.seq_mut(sid)?.bus_mut(*b).with_context(|| format!("no bus:{b}"))?.audio, schemas::track_audio())?],
        Target::Vca(v) => vec![f(&mut p.seq_mut(sid)?.vca_mut(*v).with_context(|| format!("no group:{v}"))?.params, schemas::vca())?],
        Target::Send(x) => {
            let s = p.seq_mut(sid)?;
            let owner = super::mixer::send_owner(s, *x).with_context(|| format!("no send:{x}"))?;
            let y = s.feed_mut(owner).and_then(|f| f.sends.iter_mut().find(|y| y.id == *x)).context("send")?;
            vec![f(&mut y.params, schemas::send())?]
        }
        Target::Window(w) => {
            let (owner, node) = super::color::find_window(p, &p.seq(sid).context("no timeline")?.clone(), *w)?;
            vec![ed::mutate_graph(p, sid, owner, node, |g| {
                let x = g.nodes.iter_mut().flat_map(|n| n.windows.iter_mut()).find(|x| x.id == *w).context("no window")?;
                let before = x.params.clone();
                let r = f(&mut x.params, schemas::window())?;
                for k in ["center", "size", "rotation"] {
                    if x.params.value(schemas::window(), k, Time::ZERO) != before.value(schemas::window(), k, Time::ZERO) || x.params.animated(k) != before.animated(k) {
                        super::color::outline_has_points_only(x, k)?
                    }
                }
                Ok(r)
            })?]
        }
        Target::Fx(id) => {
            let published = p.seq(sid).and_then(|s| s.video.iter().flat_map(|t| &t.clips).flat_map(|c| &c.fx).find(|e| e.id == *id && e.comp != 0)).and_then(|e| pn_model::links::fx_schema(p, e));
            // of a track, of the timeline, of a grade group
            if p.seq(sid).is_some_and(|s| s.picture_fx().any(|e| e.id == *id)) || p.groups.iter().any(|g| g.fx.iter().any(|e| e.id == *id)) {
                let mut out = None;
                with_fx(p, sid, *id, |l, i| out = Some(fx_schema_in(&l[i].kind, false).and_then(|sc| f(&mut l[i].params, sc))))?;
                return Ok(vec![out.context("fx")??]);
            }
            let s = p.seq_mut(sid)?;
            if let Some(e) = s.mix_fx_mut(*id).and_then(|l| l.iter_mut().find(|e| e.id == *id)) {
                let sc = fx_schema_in(&e.kind, true)?;
                return Ok(vec![f(&mut e.params, sc)?]);
            }
            let hit = s
                .tracks()
                .find_map(|t| {
                    if t.afx.iter().any(|e| e.id == *id) {
                        Some((t.id, 0))
                    } else {
                        t.clips.iter().find(|c| c.fx.iter().chain(&c.afx).any(|e| e.id == *id)).map(|c| (t.id, c.id))
                    }
                })
                .ok_or_else(|| crate::there::no_fx(s, *id))?;
            let tr = s.track_mut(hit.0).context("track")?;
            let (e, audio) = if hit.1 == 0 {
                (tr.afx.iter_mut().find(|e| e.id == *id), true)
            } else {
                let i = tr.index_of(hit.1).context("clip")?;
                let c = std::sync::Arc::make_mut(&mut tr.clips[i]);
                let audio = c.afx.iter().any(|e| e.id == *id);
                (c.fx.iter_mut().chain(c.afx.iter_mut()).find(|e| e.id == *id), audio)
            };
            let e = e.context("fx")?;
            let sc = match published {
                Some(s) => s,
                None => fx_schema_in(&e.kind, audio)?,
            };
            vec![f(&mut e.params, sc)?]
        }
        Target::Timeline(id) => vec![f(&mut p.seq_mut(*id)?.sizing, schemas::output_sizing())?],
        Target::Trim(id, name) => super::trims::with(p, sid, *id, name, f)?,
        Target::Still(id) => {
            let x = p.stills.iter_mut().find(|x| x.id == *id).with_context(|| format!("no still:{id}"))?;
            let r = f(&mut x.sizing, schemas::reference_sizing())?;
            ensure!(!x.sizing.any_animated(), "a still has no time: its sizing has no keyframes");
            vec![r]
        }
        Target::Media(_) | Target::Project | Target::Marker(_) | Target::Bin(_) | Target::Comp(_) | Target::Group(_) => vec![],
        Target::Job(id) => vec![f(&mut super::render::find_job(p, *id)?.params, schemas::job())?],
    })
}
/// A parameter that a target does not have, and where it is.
pub(super) fn unknown(seq: &Sequence, t: &Target, id: &str) -> String {
    format!("unknown parameter '{id}' for this target{}", elsewhere(seq, t, id).map_or(String::new(), |w| format!(". {w}")))
}
/// A parameter that exists, but on another kind of object: which one.
fn elsewhere(seq: &Sequence, t: &Target, id: &str) -> Option<String> {
    let on_clip = || schemas::clip_video().def(id).is_some() || schemas::clip_audio().def(id).is_some() || ["fade_in", "fade_out"].contains(&id);
    let clip = |c: &Id| seq.find(*c).map(|f| f.2.clone());
    Some(match t {
        // the text, and what a generator makes, are objects of their own
        Target::Clip(c) if schemas::title().def(id).is_some() && clip(c).is_some_and(|k| k.kind == ClipKind::Title) => format!("{id} is of the text: target title:{c}"),
        Target::Clip(c) if clip(c).is_some_and(|k| k.kind == ClipKind::Generator && schemas::generator(&k.generator).is_some_and(|s| s.def(id).is_some())) => {
            format!("{id} is of the generator: target generator:{c}")
        }
        Target::Clip(c) if schemas::node().def(id).is_some() => {
            let n = seq.clip(*c).and_then(|c| c.grade.as_ref()).and_then(|g| g.nodes.first()).map_or(1, |n| n.id);
            format!("{id} is a grade value: target node:{c}/{n}")
        }
        Target::Clip(c) if schemas::title().def(id).is_some() => format!("{id} belongs to titles, which clip:{c} is not"),
        Target::Clip(c) if schemas::track_audio().def(id).is_some() => {
            let track = seq.find(*c).map(|f| seq.track_label(f.0.id)).unwrap_or_default();
            format!("{id} is a parameter of tracks: target track:{track}")
        }
        Target::Node(c, _) if seq.clip(*c).is_some() && on_clip() => format!("{id} belongs to the clip: target clip:{c}"),
        Target::Track(i) if on_clip() => {
            let l = seq.track_label(*i);
            let kind = if schemas::clip_video().def(id).is_some() { "video" } else { "audio" };
            format!("{id} is a parameter of clips: for all clips on {l}, targets=[\"track:{l} and {kind}\"]")
        }
        _ => return None,
    })
}
pub fn fx_schema(kind: &str) -> Result<SchemaRef> {
    schemas::video_fx(kind).or_else(|| schemas::audio_fx(kind)).with_context(|| {
        format!(
            "unknown effect '{kind}'. Similar: {}. List with fx(op=list).",
            nearest(kind, schemas::VIDEO_FX.iter().chain(schemas::AUDIO_FX).map(|s| s.id)).join(", ")
        )
    })
}
/// Some ids name a video and an audio effect (noise_reduction): where an effect is says which one it is.
pub fn fx_schema_in(kind: &str, audio: bool) -> Result<SchemaRef> {
    match if audio { schemas::audio_fx(kind) } else { schemas::video_fx(kind) } {
        Some(s) => Ok(s),
        None => fx_schema(kind),
    }
}
/// Why there is no time of a keyframe.
fn no_time(given: bool) -> &'static str {
    if given { "the keyframes of a group count from the head of every clip in it, so no place of the timeline is one of theirs: set them with param_set, {\"keys\": [{\"t\": seconds, \"v\": value}]}" } else { "at is required" }
}
/// Clip-local key time for a timeline time.
pub fn key_time(p: &Project, seq: &Sequence, t: &Target, at: Option<Time>) -> Option<Time> {
    let at = at?;
    // what a group has runs with each of its clips: the time is that of the one that is there
    if let Some(g) = group_of(p, t) {
        return seq.video.iter().rev().flat_map(|t| &t.clips).find(|c| c.group == g && c.contains(at)).map(|c| c.local_time(at));
    }
    match t {
        Target::Node(o, _) if *o == seq.id => Some(at),
        Target::Clip(c) | Target::Node(c, _) | Target::Title(c) | Target::Generator(c) | Target::Transition(c, _) => {
            seq.clip(*c).map(|c| c.local_time(at))
        }
        Target::Fx(id) => seq
            .tracks()
            .flat_map(|t| t.clips.iter())
            .find(|c| c.fx.iter().chain(&c.afx).any(|e| e.id == *id))
            .map(|c| c.local_time(at))
            .or(Some(at)),
        // the time of a composition is that of the content it is used on (K-5)
        Target::CompNode(id, _) => seq
            .video
            .iter()
            .flat_map(|t| &t.clips)
            .find(|c| (c.kind == ClipKind::Comp && c.comp == *id) || c.fx.iter().any(|f| f.comp == *id))
            .map(|c| pn_model::links::comp_time(p, c, at))
            .or(Some(at)),
        Target::Window(w) => seq
            .tracks()
            .flat_map(|t| t.clips.iter())
            .find(|c| c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|n| n.windows.iter().any(|x| x.id == *w))))
            .map(|c| c.local_time(at)),
        _ => Some(at),
    }
}
/// The group of clips whose grade a node or a window is in.
fn group_of(p: &Project, t: &Target) -> Option<Id> {
    let nodes = |g: &GradeGroup| g.pre.iter().chain(&g.post).flat_map(|x| x.nodes.clone()).collect::<Vec<_>>();
    match t {
        Target::Node(o, _) => p.groups.iter().find(|g| g.id == *o),
        Target::Window(w) => p.groups.iter().find(|g| nodes(g).iter().any(|n| n.windows.iter().any(|x| x.id == *w))),
        _ => None,
    }
    .map(|g| g.id)
}
/// A time that was given is one of a clip of the group.
fn timed(p: &Project, seq: &Sequence, t: &Target, at: Option<Time>) -> Result<()> {
    if let (Some(at), Some(g)) = (at, group_of(p, t)) {
        ensure!(
            key_time(p, seq, t, Some(at)).is_some(),
            "no clip of group:{g} is at {} in '{}': keys of a group count from the start of each of its clips, so at lies in one of them",
            tc(seq, at),
            seq.name
        )
    }
    Ok(())
}
/// What an automatic parameter that is not set comes to on this target: the number in use.
pub(crate) fn automatic(p: &ProjectRef, seq: &SequenceRef, t: &Target, d: &ParamDef) -> Option<pn_render::automatic::Automatic> {
    use pn_render::automatic::{At, automatic};
    if !d.auto {
        return None;
    }
    // how a picture is scaled where its clip does not say it: as the timeline says
    if let (Target::Clip(_), "fit") = (t, d.id) {
        return Some(pn_render::automatic::Automatic { value: seq.scaling as f32, headroom: 1.0, measured: false, stale: false });
    }
    let (clip, at) = match t {
        Target::Fx(f) => (seq.tracks().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().any(|x| x.id == *f))?.id, At::Effect(*f)),
        Target::Node(c, n) => (*c, At::Node(*n)),
        _ => return None,
    };
    automatic(p, seq, clip, at, d, Time::ZERO)
}
/// The value in use: what is set, what the keyframes say, or what an automatic one comes to.
pub(crate) fn current(p: &ProjectRef, seq: &SequenceRef, t: &Target, ps: &ParamSet, s: SchemaRef, i: usize, at: Time) -> [f32; 4] {
    let d = &s.defs[i];
    if s.id == schemas::title().id && ps.is_default(d.id)
        && let Some(u) = under(seq, t).filter(|u| u.find(d.id).is_some())
    {
        return u.get(s, i, at);
    }
    match automatic(p, seq, t, d).filter(|_| ps.is_default(d.id) || ps.is_off(d.id)) {
        Some(a) => [a.value, 0.0, 0.0, 0.0],
        None => ps.get(s, i, at),
    }
}
/// The text in use.
fn text_in_use(seq: &Sequence, t: &Target, ps: &ParamSet, id: &str) -> String {
    under(seq, t).filter(|_| ps.is_default(id)).map_or_else(|| ps.text(id).to_string(), |u| u.text(id).to_string())
}
/// What lies under the values of captions: the look that all have, and under those of one the style of its track. None: the defaults do.
pub(crate) fn under(seq: &Sequence, t: &Target) -> Option<ParamSet> {
    match t {
        Target::Title(c) => pn_render::titles::under(seq, seq.find(*c).filter(|f| f.0.kind == TrackKind::Subtitle)?.2),
        Target::Track(i) => seq.track(*i).filter(|t| t.kind == TrackKind::Subtitle).map(|_| pn_render::titles::under_style(seq)),
        _ => None,
    }
}
pub(crate) fn describe(s: &ParamSchema, d: &ParamDef) -> Value {
    // (in the number that is spoken, G-52a)
    let (spoken, kept) = (pn_model::spoken::def(s.id, d), d);
    let d = &spoken;
    let mut o = json!({"id": d.id, "name": d.en, "name_zh": d.zh, "type": format!("{:?}", d.ty).to_lowercase(), "default": if d.ty == ParamType::Str { json!(d.choices.get(d.def[0] as usize).copied().unwrap_or_else(|| pn_model::plugins::text_default(d))) } else { pn_model::params::value_json(d, &d.def) }, "group": d.group});
    if d.ty != ParamType::Str && d.choices.is_empty() && d.ty != ParamType::Bool {
        o["min"] = pn_model::params::num(d.min);
        o["max"] = pn_model::params::num(d.max)
    }
    if !d.choices.is_empty() {
        o["choices"] = json!(d.choices)
    }
    if !d.unit.is_empty() {
        o["unit"] = json!(d.unit)
    }
    if d.ty.comps() > 1 {
        o["components"] = json!(value::components(s.id, d))
    }
    if d.auto {
        o["auto"] = json!(true);
        o["note"] = json!(if d.id == "fit" {
            "not set = as the timeline says (timeline op=settings, scaling); a value that is set stays when the timeline's changes"
        } else {
            "not set = automatic: the application finds it for the clip (param_get says what it is); a value that is set stays, also when it equals the default"
        })
    }
    if let Some((_, _, n)) = NOTES.iter().find(|n| n.0 == s.id && n.1 == d.id) {
        o["note"] = json!(n)
    }
    // (of the definition: it speaks it itself)
    if let Some(n) = pn_model::spoken::says(s.id, kept) {
        o["note"] = json!(n)
    }
    o
}
/// What a number means where its unit does not say it: (schema, parameter, meaning).
const NOTES: &[(&str, &str, &str)] = &[
    ("clip_video", "position", "pixels of the timeline from the centre; y points down"),
    ("clip_video", "anchor", "pixels of the clip from its middle: this point lies at position, and the clip turns and grows about it"),
    ("clip_video", "zoom", "factor: 1 = 100 %; \"120 %\" is read too"),
    ("clip_video", "rotation", "degrees clockwise about the anchor"),
    ("clip_video", "orient", "turned along the path that position takes, on top of rotation; nothing where position has no keyframes"),
    ("clip_video", "pitch", "degrees about the horizontal line through the anchor, after rotation; + pushes the top away. The camera is two heights of the timeline in front of the anchor"),
    ("clip_video", "yaw", "degrees about the vertical line through the anchor, after rotation and pitch; + pushes the right side away. Camera: see pitch"),
    ("clip_video", "flip_h", "left and right exchanged, about the anchor: with an anchor beside the middle the picture moves by twice of it"),
    ("clip_video", "flip_v", "top and bottom exchanged, about the anchor: with an anchor beside the middle the picture moves by twice of it"),
    ("clip_video", "input_position", "pixels of the timeline: the picture inside of its own frame, before its transform and its crop; what is moved out of that frame is not seen"),
    ("output_sizing", "position", "pixels of the timeline: the finished picture in the frame, after the timeline's effects and grade; subtitles lie on it and stay where they are"),
    ("output_sizing", "blanking", "pixels of the timeline from each side that are black, over the sized picture and under the subtitles"),
    ("reference_sizing", "position", "pixels of the timeline: where the still lies when something is compared with it"),
    ("node", "position", "pixels of the timeline: the picture that goes into the node, before its noise reduction; the node's key stays where it is (key_moves takes it along)"),
    ("window", "center", "fraction of the frame"),
    ("window", "size", "half of the width and height, as a fraction of the frame"),
    ("node", "matte", "\"media:7\": the picture of another medium limits the node, frame by frame beside the clip's own; \"\" = none"),
    ("node", "matte_offset", "frames of the matte: 1 = its next frame, -1 = the one before; beyond its ends its first and its last frame stay"),
    ("node", "curve_shape", "the number of one of the node's kept curves: keys are set with keyframe(op=add, param=curve_shape) and grade(op=set_curve, at=), between two keys every value of the curves goes evenly"),
    ("window", "shape", "the number of one of the window's kept outlines: keys are set with keyframe(op=add, param=shape) and grade_node(op=window_set, points, at=)"),
    ("node", "lut_intensity", "share of the LUT's mix, with keys"),
    ("node", "node_space", "a colour space, or lab (CIE L*a*b*): what lift, gamma, gain, offset, contrast, curves of channels, blur, sharpness and noise reduction work on; \"\" = the working space"),
    ("node", "channel_1", "off: the node leaves this channel of its space as it is (red; in lab the lightness)"),
    ("node", "alpha_out", "the key of the node is what there is of the clip"),
    ("node", "exposure", "stops, in linear light"),
    ("node", "temp", "+ is warmer; 100 = 75 mired"),
    ("node", "tint", "+ is more magenta"),
    ("node", "lift", "c + lift * (1 - c) on the values of the node's space (log when colour managed); 0 = none; master is added to every channel"),
    ("node", "gamma", "c to the power of 1 / gamma, after lift and gain; 1 = none"),
    ("node", "gain", "factor after lift; 1 = none; master multiplies every channel"),
    ("node", "offset", "added to the values of the node's space; 0 = none; master is added to every channel"),
];
fn get(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = seq_for(app, a)?;
    let (addr, param, comp) = split_param(a.need("target")?);
    let t = resolve(app, &seq, &addr)?;
    let at = a.time("at", app, &seq)?;
    if let Some(x) = at {
        match clip_of(&seq, &t) {
            Some(c) => crate::there::within(&seq, c, x)?,
            None => crate::there::inside(&seq, x)?,
        };
    }
    let kt = key_time(&app.project(), &seq, &t, at);
    let mut only = a.strings("params");
    only.extend(param.clone());
    let all = a.bool("all").unwrap_or(false) || !only.is_empty();
    let wanted = |id: &str| only.is_empty() || only.iter().any(|o| o == id);
    let project = app.project();
    let mut p = to_read(&project, seq.id, &t);
    let pick = |v: Value| comp.and_then(|c| v.get(c).cloned()).unwrap_or(v);
    let mut found = vec![];
    // what can have no effect there is not offered (and refused when it is set)
    let strict = pn_model::actor() != "person";
    let offered = |s: SchemaRef, id: &str| !strict || crate::applies::in_set(&project, &seq, &t, s, id);
    for o in only.iter().filter(|_| strict) {
        if let Some(why) = crate::applies::idle(&project, &seq, &t, o) {
            bail!("{why}")
        }
    }
    let of_job = match t {
        Target::Job(id) if id != 0 => project.queue.iter().find(|j| j.id == id).and_then(|j| project.seq(j.sequence)).cloned().unwrap_or_else(|| seq.clone()),
        _ => seq.clone(),
    };
    let mut parts = with_sets(&mut p, seq.id, &t, |ps, s| {
        if all {
            let defs: Vec<Value> = s
                .defs
                .iter()
                .enumerate()
                .filter(|(_, d)| wanted(d.id) && offered(s, d.id))
                .map(|(i, d)| {
                    found.push(d.id.to_string());
                    let mut o = describe(s, d);
                    o["value"] = if d.ty == ParamType::Str { value::shown(&of_job, d.id, json!(text_in_use(&seq, &t, ps, d.id))) } else { value::shown(&seq, d.id, pick(pn_model::spoken::show_value(s.id, d, &pn_model::params::value_json(d, &current(&project, &seq, &t, ps, s, i, kt.unwrap_or_default()))))) };
                    if let Some(x) = pn_model::exact::number(ps, d).filter(|_| ps.link(d.id).is_none()) {
                        o["value"] = json!(x)
                    }
                    if let Some(a) = automatic(&project, &seq, &t, d).filter(|_| ps.is_default(d.id) || ps.is_off(d.id)) {
                        o["automatic"] = json!(true);
                        o["headroom"] = json!(a.headroom);
                    }
                    if ps.animated(d.id) {
                        o["animated"] = json!(true)
                    }
                    if ps.is_off(d.id) {
                        o["enabled"] = json!(false)
                    }
                    if let Some(e) = ps.link(d.id) {
                        o["link"] = json!(&*e.text)
                    }
                    o
                })
                .collect();
            return Ok(json!({"schema": s.id, "params": defs}));
        }
        let mut v = pn_model::exact::view(&ps, s, ps.to_view(s, kt));
        pn_model::spoken::show_view(s.id, &mut v);
        // what is not set and automatic is in use too
        let found: serde_json::Map<String, Value> = s
            .defs
            .iter()
            .filter(|d| ps.is_default(d.id) || ps.is_off(d.id))
            .filter_map(|d| Some((d.id.to_string(), json!(automatic(&project, &seq, &t, d)?.value))))
            .collect();
        for k in pn_model::duck::LISTENS.map(|x| x.0).into_iter().chain([pn_model::duck::FX_KEY]).chain(["audio_of", "burn_track", "matte_of"].into_iter().filter(|_| s.id == "job")) {
            if let Some(x) = v.get_mut(k) {
                *x = value::shown(&of_job, k, x.take())
            }
        }
        let mut o = json!({"schema": s.id, "values": v});
        if !found.is_empty() {
            o["automatic"] = json!(found)
        }
        Ok(o)
    })?;
    let mut own = None;
    if let Some(s) = objects::table(&t) {
        let values: Vec<(&ParamDef, Value)> = s.defs.iter().filter(|d| wanted(d.id) && offered(s, d.id)).filter_map(|d| Some((d, objects::get(&p, Some(&seq), &t, d.id)?))).collect();
        found.extend(values.iter().map(|v| v.0.id.to_string()));
        own = Some(if all {
            let defs: Vec<Value> = values
                .into_iter()
                .map(|(d, v)| {
                    let mut o = describe(s, d);
                    o["default"] = objects::default_of(&p, &t, d);
                    o["value"] = pick(v);
                    o
                })
                .collect();
            json!({"schema": s.id, "params": defs})
        } else {
            let m: serde_json::Map<String, Value> = values.into_iter().filter(|(d, v)| *v != objects::default_of(&p, &t, d)).map(|(d, v)| (d.id.to_string(), v)).collect();
            json!({"schema": s.id, "values": m})
        });
    }
    for o in &only {
        ensure!(found.iter().any(|f| f == o), "unknown parameter '{o}' for {addr}. Use param_get(target, all=true) to list them.")
    }
    if !only.is_empty() {
        parts.retain(|p| p["params"].as_array().is_some_and(|l| !l.is_empty()));
        own = own.filter(|p| p["params"].as_array().is_some_and(|l| !l.is_empty()));
    }
    let mut o = match (parts.len(), own) {
        (0, Some(own)) => own,
        (0, None) => json!({}),
        (n, own) => {
            let mut o = if n == 1 { parts.into_iter().next().unwrap_or_default() } else { json!({"sets": parts}) };
            if let Some(own) = own {
                o["own"] = own
            }
            o
        }
    };
    if let (Target::Clip(c), true) = (&t, only.is_empty()) {
        if let Some(c) = seq.clip(*c) {
            o["fade_in"] = json!(c.fade_in.secs());
            o["fade_out"] = json!(c.fade_out.secs());
            o["enabled"] = json!(c.enabled);
            o["name"] = json!(c.name)
        }
    }
    if let (Target::Media(id), true) = (&t, only.is_empty()) {
        if let Some(m) = p.media.get(id) {
            o["color_space"] = json!(m.color_space());
            o["range"] = json!(m.range_override);
            o["exposure"] = json!(m.exposure);
            o["pipeline"] = json!(p.resolve_pipeline(None, Some(m)))
        }
    }
    if a.bool("why") == Some(true) {
        let ids: Vec<String> = if only.is_empty() { found.clone() } else { only.clone() };
        let m: serde_json::Map<String, Value> = ids.into_iter().filter_map(|i| Some((i.clone(), json!(crate::why::explain(&p, &seq, &t, &i, at.unwrap_or(app.playhead(&seq)))?)))).collect();
        o["why"] = json!(m);
    }
    Ok(o.into())
}
/// Keys may say where they are on the timeline ("at"); what lies outside of the visible part of the clip is told.
fn placed_keys(app: &App, seq: &SequenceRef, t: &Target, id: &str, v: &Value) -> Result<Value> {
    let Some(ks) = v.get("keys").and_then(Value::as_array) else { return Ok(v.clone()) };
    let mut out = vec![];
    for k in ks {
        let mut k = k.clone();
        if let Some(at) = k.get("at").cloned() {
            ensure!(k.get("t").is_none(), "{id}: a key has 't' (seconds in the clip) or 'at' (time on the timeline), not both");
            let x = key_time(&app.project(), seq, t, Some(parse_time(&at, app, seq)?)).with_context(|| format!("{id}: the key at {at} is not inside of a clip"))?;
            k["t"] = json!(x.secs());
            if let Some(m) = k.as_object_mut() {
                m.remove("at");
            }
        }
        out.push(k)
    }
    let times: Vec<f64> = out.iter().filter_map(|k| k["t"].as_f64()).collect();
    let mut all = v.clone();
    all["keys"] = json!(out);
    if all.get("loop").is_none_or(Value::is_null) {
        outside(seq, t, id, &times);
    }
    Ok(all)
}
/// The clip whose content a target's keys count in.
fn clip_of<'a>(seq: &'a Sequence, t: &Target) -> Option<&'a ClipRef> {
    let all = || seq.tracks().flat_map(|t| t.clips.iter());
    match t {
        Target::Clip(c) | Target::Node(c, _) | Target::Title(c) | Target::Generator(c) | Target::Transition(c, _) => seq.clip(*c),
        Target::Fx(id) => all().find(|c| c.fx.iter().chain(&c.afx).any(|e| e.id == *id)),
        Target::Window(w) => all().find(|c| c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|n| n.windows.iter().any(|x| x.id == *w)))),
        _ => None,
    }
}
/// Tells of keys (seconds of content) that lie where the clip shows nothing.
fn outside(seq: &Sequence, t: &Target, id: &str, times: &[f64]) {
    let Some(c) = clip_of(seq, t) else { return };
    let (a, b) = (c.local_time(c.start).secs(), c.local_time(c.end()).secs());
    let n = times.iter().filter(|x| **x < a - 1e-6 || **x > b + 1e-6).count();
    if n > 0 {
        value::warn(format!("{id}: {n} of {} keys lie outside of what clip:{} shows ([{}..{}) on the timeline, t {a:.3} to {b:.3} s); {{\"at\": \"clip:{}.start\"}} places a key on the timeline", times.len(), c.id, seq.rate.to_frame_round(c.start), seq.rate.to_frame_round(c.end()), c.id))
    }
}
fn set(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = seq_for(app, a)?;
    let vals = a.get("values").and_then(|v| v.as_object()).context("values must be an object")?.clone();
    ensure!(!vals.is_empty(), "values is empty");
    let mut names = a.strings("targets");
    if let Some(t) = a.str("target") {
        names.insert(0, t.into())
    }
    ensure!(!names.is_empty(), "give target or targets");
    let mut targets = vec![];
    for n in &names {
        match resolve(app, &seq, n) {
            Ok(t) => targets.push(t),
            Err(e) => {
                let v = select(app, &seq, n).map_err(|_| e)?;
                ensure!(!v.is_empty(), "'{n}' matched no clips");
                targets.extend(v.into_iter().map(Target::Clip))
            }
        }
    }
    let at = a.time("at", app, &seq)?;
    // at means a key: what has none is not set as a whole instead (the window sets values at its playhead as it needs)
    let strict = pn_model::actor() != "person";
    let said: Vec<String> = targets.iter().map(|t| spoken(&seq, t)).collect();
    // only repeated keys join into one step; a value that is typed or chosen is a step of its own (G-10)
    let key = if a.bool("merge") == Some(true) { format!("param:{}:{}", names.join(","), vals.keys().cloned().collect::<Vec<_>>().join(",")) } else { String::new() };
    let now = app.project();
    let ask = crate::keyed::strict(a);
    let ((), info) = app.mutate_key(a, &format!("Set {}", vals.keys().cloned().collect::<Vec<_>>().join(", ")), &key, |p| {
        for (t, name) in targets.iter().zip(&said) {
            let points = crate::printer::values(&now, &seq, t, &vals, at)?;
            let vals = points.as_ref().unwrap_or(&vals);
            let sized = super::sizing::spelled(t, vals)?;
            let vals = sized.as_ref().unwrap_or(vals);
            let kt = key_time(p, &seq, t, at);
            if at.is_some() && strict {
                keyed(&seq, t, name, at, vals)?;
                timed(p, &seq, t, at)?
            }
            // a key where the clip shows nothing is told, as keyframe(op=add) tells it
            let keyed = |ps: &ParamSet, k: &str| {
                if let Some(x) = kt.filter(|_| ps.animated(k)) {
                    outside(&seq, t, k, &[x.secs()])
                }
            };
            for (k, v) in vals {
                crate::applies::check(p, &seq, t, k)?;
                let shape = matches!((t, k.as_str()), (Target::Window(_), pn_model::shapes::POINTS) | (Target::Node(..), pn_model::shapes::CURVES));
                ensure!(!shape, "{k} is no number: a key holds what is there at that moment (grade op=set_curve at=, grade_node op=window_set at= change it)");
                crate::applies::later_of_clip(&seq, t, k, v)
            }
            // two fades that are given together are read together, in whatever order they come
            if let (Target::Clip(c), true) = (t, ["fade_in", "fade_out"].iter().all(|k| vals.contains_key(*k))) {
                let c = p.clip_mut(seq.id, *c)?;
                c.set_fade_in(Time::ZERO);
                c.set_fade_out(Time::ZERO)
            }
            if let (Target::Clip(c), Some(on)) = (t, vals.get("enabled").and_then(Value::as_bool)) {
                let these: Vec<Id> = targets.iter().filter_map(|t| if let Target::Clip(c) = t { Some(*c) } else { None }).collect();
                if these.first() == Some(c) {
                    crate::applies::linked_stay(&seq, &these, if on { "as it is" } else { "on" }, if on { "edit(op=enable, clips) takes it along" } else { "edit(op=disable, clips) takes it along" })
                }
            }
            let mut left: Vec<&String> = vals.keys().collect();
            let mut seen: Vec<SchemaRef> = vec![];
            if let Some(s) = objects::table(t) {
                seen.push(s);
                for (k, v) in vals {
                    // names of earlier versions
                    let id = if k == "notes" { "note" } else { k.as_str() };
                    let Some(d) = s.def(id) else { continue };
                    ensure!(at.is_none() || !strict || id == "freeze", "{k} of {name} cannot have keys: leave at out; nothing was done");
                    let v = match (id, v) {
                        ("fade_in" | "fade_out", Value::String(_)) => {
                            let t = parse_dur(v, seq.rate).with_context(|| format!("{k}: {v} is not a duration in a unit it takes: seconds (1.5), \"12f\", \"00:00:01:12\""))?.secs();
                            value::read_as(k, format!("{t} s"));
                            json!(t)
                        }
                        ("keywords", Value::Array(l)) => json!(l.iter().map(|x| x.as_str().with_context(|| format!("keywords: expected texts, not {x}"))).collect::<Result<Vec<_>>>()?.join(", ")),
                        _ => v.clone(),
                    };
                    if matches!(t, Target::Project) && id == "output" && vals.contains_key("peak_nits") {
                        objects::set_output_with_peak(p, &v)?
                    } else {
                        objects::set(app, p, seq.id, t, d, &v, at)?
                    }
                    left.retain(|x| *x != k)
                }
            }
            let mut draft = None;
            if let Target::Job(id) = t {
                // a job's parameter goes back to what its preset says
                let j = super::render::find_job(p, *id)?;
                draft = Some(j.clone()).filter(|j| j.id == 0);
                // said again, it is looked at anew
                if vals.contains_key("range") {
                    pn_model::queue::anew(j)
                }
                left.retain(|k| !(vals[*k].is_null() && super::render::reset(j, k)));
            }
            // a job names tracks of its own timeline
            let of_job = match t {
                Target::Job(id) if *id != 0 => p.queue.iter().find(|j| j.id == *id).and_then(|j| p.seq(j.sequence)).cloned(),
                _ => None,
            };
            let under = under(&seq, t);
            with_sets(p, seq.id, t, |ps, s| {
                seen.push(s);
                let before = ps.clone();
                let mine: Vec<&String> = left.iter().copied().filter(|k| s.find(k).is_some()).collect();
                let all = mine.clone();
                for k in mine {
                    let d = s.def(k).unwrap();
                    let v = &vals[k];
                    if let Some(x) = kt.filter(|_| super::auto_key::by_itself(app, t) && owner(&seq, t).zip(at).is_none_or(|(c, at)| c.contains(at)) && d.ty != ParamType::Str && !ps.animated(k) && !v.is_null() && v.get("keys").is_none() && v.get("axes").is_none() && v.get("enabled").is_none() && !crate::applies::of_other_half(&seq, t, s, k)) {
                        // (a key with what is there, then the value as it is given)
                        let there = current(&now, &seq, t, ps, s, s.find(k).unwrap_or_default(), x);
                        ps.add_key(s, k, Keyframe::vec(x, there))?
                    }
                    if at.is_some() && strict {
                        ensure!(ps.animated(k), "{k} of {name} has no keys, so there is none to set at a time: without at the value holds for the whole of it; keyframe(op=add, target=\"{name}\", param=\"{k}\", at=..., value=...) sets the first key. Nothing was done");
                        ensure!(!v.is_null(), "null takes every key of {k} away: leave at out, or keyframe(op=remove, target=\"{name}\", param=\"{k}\", at=...) takes one; nothing was done");
                        ensure!(v.get("keys").is_none() && v.get("axes").is_none(), "{k}: keys have times of their own: leave at out; nothing was done");
                    }
                    if let Some(x) = v.as_object().filter(|o| o.contains_key("add") || o.contains_key("mul")).and_then(|o| o.keys().find(|x| !["add", "mul"].contains(&x.as_str()))) {
                        bail!("{k}: a relative value has add and mul, not '{x}'; nothing was done")
                    }
                    if let Some(o) = v.as_object().filter(|o| o.contains_key("add") || o.contains_key("mul")) {
                        let i = s.find(k).unwrap();
                        // of every key, when there are keys and no time
                        let each = ps.keys(k).filter(|k| kt.is_none() && !k.is_empty()).cloned();
                        let mut cur = current(&now, &seq, t, ps, s, i, kt.unwrap_or_default());
                        // one number means all components here: a relative change of all is what it says
                        let get = |x: &Value, rest: f32| -> Result<Vec<f32>> {
                            let x = if x.is_object() { value::vector(s, d, x)? } else { x.clone() };
                            Ok(match &x {
                                Value::Array(a) => {
                                    ensure!(a.len() <= d.ty.comps() && a.iter().all(|v| v.is_number() || v.is_null()), "{k}: expected up to {} numbers, not {x}", d.ty.comps());
                                    a.iter().map(|v| v.as_f64().map_or(rest, |v| v as f32)).collect()
                                }
                                v => vec![v.as_f64().with_context(|| format!("{k}: expected a number, not {v}"))? as f32; d.ty.comps()],
                            })
                        };
                        let (add, mul) = (o.get("add").map(|x| get(x, 0.0)).transpose()?, o.get("mul").map(|x| get(x, 1.0)).transpose()?);
                        // (of the number that is spoken, G-52a)
                        let said = pn_model::spoken::of(s.id, k);
                        let change = |v: &mut [f32; 4]| {
                            v.iter_mut().for_each(|c| *c = said.show32(*c));
                            v.iter_mut().zip(add.iter().flatten()).for_each(|(c, x)| *c += x);
                            v.iter_mut().zip(mul.iter().flatten()).for_each(|(c, x)| *c *= x);
                            v.iter_mut().for_each(|c| *c = said.keep32(*c));
                        };
                        if each.is_some() && ps.split(k) {
                            // every axis as a parameter of its own, one that stands still too
                            for c in 0..d.ty.comps() {
                                let Some((mut one, table)) = ps.axis(s, i, c) else { continue };
                                let x = &table.defs[0];
                                let own = |v: &mut [f32; 4]| {
                                    let mut all = [0.0; 4];
                                    all[c] = v[0];
                                    change(&mut all);
                                    v[0] = all[c]
                                };
                                let list = one.keys(x.id).cloned();
                                let still = [Keyframe::new(Time::ZERO, one.get(table, 0, Time::ZERO)[0])];
                                let new = crate::keyed::each(x, name, list.as_ref().map_or(&still[..], |l| l.as_slice()), own, ask)?;
                                for k in &new {
                                    let mut v = d.def;
                                    v[c] = k.v[0];
                                    value::note(s, d, &v)
                                }
                                if list.is_some() { one.set_keys(table, x.id, new)? } else { one.set(table, x.id, new[0].v, None)? }
                                ps.put_axis(s, i, c, &one)?
                            }
                            left.retain(|x| *x != k);
                            continue;
                        }
                        if let Some(keys) = each {
                            let new = crate::keyed::each(d, name, &keys, change, ask)?;
                            for k in &new {
                                value::note(s, d, &k.v)
                            }
                            ps.set_keys(s, k, new)?;
                            left.retain(|x| *x != k);
                            continue;
                        }
                        let was = pn_model::exact::number(ps, d).or(Some(cur[0] as f64));
                        change(&mut cur);
                        value::put(ps, s, k, cur, kt)?;
                        under.iter().for_each(|u| value::over(ps, s, k, u));
                        let by = |x: &str, rest: f64| o.get(x).map_or(rest, |v| v.as_f64().unwrap_or(rest));
                        value::changed(ps, d, was, by("add", 0.0), by("mul", 1.0));
                        keyed(ps, k);
                    } else {
                        let v = placed_keys(app, &seq, t, k, v)?;
                        let v = if s.id == pn_audio::ir::KIND && k == "ir" { crate::responses::of_item(&app.project(), &v)? } else { v };
                        let v = value::kept_of(s, k, &v);
                        // (a part of a value: the rest is what is seen)
                        let part = v.as_array().is_some_and(|a| a.iter().any(Value::is_null)) || v.is_object();
                        if let Some(u) = under.as_ref().filter(|u| part && ps.is_default(k) && u.find(k).is_some()) {
                            ps.take(k, u)
                        }
                        value::set(ps, s, k, &v, kt, Some(of_job.as_ref().unwrap_or(&seq)))?;
                        if let Some(u) = under.as_ref().filter(|_| !v.is_null()) {
                            value::over(ps, s, k, u)
                        }
                        keyed(ps, k);
                        if let (true, Target::Track(own)) = (pn_model::duck::LISTENS.iter().any(|x| x.0 == k), t) {
                            let what = if k == pn_model::duck::SOURCE { "duck under itself; use another audio track".to_string() } else { format!("be its own key; \"{}\" is its own sound", value::OWN) };
                            ensure!(pn_model::duck::named(ps, k) != Some(*own), "{k}: {} cannot {what}", seq.track_label(*own))
                        }
                    }
                    left.retain(|x| *x != k);
                }
                if s.id == "job" {
                    crate::sound_file::set(ps, all.iter().copied())?
                }
                for k in all {
                    crate::applies::later(name, s, &before, ps, k)
                }
                Ok(())
            })?;
            ensure!(
                left.is_empty(),
                "unknown parameter(s) {} for this target. {}. Use param_get(target, all=true) to list them.",
                left.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "),
                elsewhere(&seq, t, left[0]).unwrap_or_else(|| format!("Did you mean {}", nearest(left[0], seen.iter().flat_map(|s| s.defs.iter().map(|d| d.id))).join(", ")))
            );
            if let Target::Fx(id) = t {
                crate::ducking::fx_key(p, seq.id, *id)?
            }
            // two languages stay on each other, unless somebody says where they are
            if let Target::Track(i) = t && under.is_some() && !vals.contains_key("position") {
                super::subtitles::restack(p, seq.id, &[*i])?
            }
            if let Some(was) = draft {
                super::render::of_draft(&was, &p.draft)
            }
        }
        Ok(())
    })?;
    // what these numbers are, where the file keeps others (G-52a)
    let mut info = info;
    let nodes = targets.iter().any(|t| matches!(t, Target::Node(..)));
    let said: serde_json::Map<String, Value> = vals.keys().filter(|_| nodes).filter_map(|k| Some((k.clone(), json!(pn_model::spoken::says("node", schemas::node().def(k)?)?)))).collect();
    if !said.is_empty() {
        info["numbers"] = json!(said)
    }
    Ok(info.into())
}
/// The address of a target, as it is written.
fn spoken(seq: &Sequence, t: &Target) -> String {
    match t {
        Target::Clip(i) => format!("clip:{i}"),
        Target::Node(c, n) => format!("node:{c}/{n}"),
        Target::Fx(i) => format!("fx:{i}"),
        Target::Title(i) => format!("title:{i}"),
        Target::Generator(i) => format!("generator:{i}"),
        Target::Transition(i, head) => format!("transition:{i}.{}", if *head { "head" } else { "tail" }),
        Target::Window(i) => format!("window:{i}"),
        Target::Track(i) => format!("track:{}", seq.track_label(*i)),
        Target::Master => "master".into(),
        Target::Media(i) => format!("media:{i}"),
        Target::Project => "project".into(),
        Target::Timeline(i) => format!("timeline:{i}"),
        Target::Marker(i) => format!("marker:{i}"),
        Target::Bin(i) => format!("bin:{i}"),
        Target::Still(i) => format!("still:{i}"),
        Target::Trim(i, t) => trim_address(seq, *i, t),
        Target::Job(i) => format!("job:{i}"),
        Target::Bus(i) => format!("bus:{i}"),
        Target::Send(i) => format!("send:{i}"),
        Target::Vca(i) | Target::Group(i) => format!("group:{i}"),
        Target::Comp(i) => format!("comp:{i}"),
        Target::CompNode(c, n) => format!("comp:{c}/{n}"),
    }
}
pub(crate) fn trim_address(_: &Sequence, id: Id, target: &str) -> String {
    format!("trim:{id}/{target}")
}
/// A key is set inside of what the clip shows.
fn keyed(seq: &Sequence, t: &Target, name: &str, at: Option<Time>, vals: &serde_json::Map<String, Value>) -> Result<()> {
    let (Some(at), Some(c)) = (at, owner(seq, t)) else { return Ok(()) };
    ensure!(
        c.contains(at) || at == c.end(),
        "at {} is outside of {name} ({} to {}): {} would get a key that is never shown; nothing was done",
        tc(seq, at),
        tc(seq, c.start),
        tc(seq, c.end()),
        vals.keys().cloned().collect::<Vec<_>>().join(", ")
    );
    Ok(())
}
/// The clip that a target belongs to.
pub(super) fn owner(seq: &Sequence, t: &Target) -> Option<ClipRef> {
    match t {
        Target::Clip(c) | Target::Node(c, _) | Target::Title(c) | Target::Generator(c) | Target::Transition(c, _) | Target::Trim(c, _) => seq.clip(*c).cloned(),
        Target::Fx(id) => seq.tracks().flat_map(|t| &t.clips).find(|c| c.fx.iter().chain(&c.afx).any(|e| e.id == *id)).cloned(),
        Target::Window(w) => seq.tracks().flat_map(|t| &t.clips).find(|c| c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|n| n.windows.iter().any(|x| x.id == *w)))).cloned(),
        _ => None,
    }
}
/// Many keyframes of any parameters in one step. All are found at their times before any of them changes.
fn edit_keys(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let tol = Time(seq.rate.frame_dur().0 / 2);
    struct Edit {
        at: Time,
        to: Option<Time>,
        raw: Value,
    }
    // by parameter, in order of appearance
    let mut by: Vec<(Target, String, Vec<Edit>)> = vec![];
    let list = a.list("edits");
    ensure!(!list.is_empty(), "op=edit needs edits");
    for (n, e) in list.iter().enumerate() {
        let e = Args::new(e.clone()).with_context(|| format!("edits[{n}]"))?;
        let (text, time, on) = (json!({"type": "string"}), json!({"type": ["string", "number"]}), json!({"type": "boolean"}));
        let props = json!({
            "target": text, "param": text, "at": time, "to": time, "v": {}, "interp": {"type": "string", "enum": INTERPS}, "handles": {}, "preset": {"type": "string", "enum": pn_model::curves::PRESETS},
            "ease": {"type": "array", "items": {"type": "number"}, "minItems": 4, "maxItems": 4}, "enabled": on, "remove": on, "copy": on, "add": on
        });
        let e = Args::new(crate::check::members(&format!("edits[{n}]"), props, e.raw())?)?;
        let (addr, p, _) = split_param(e.str("target").or(a.str("target")).context("edits need a target")?);
        let t = resolve(app, &seq, &addr)?;
        let param = e.str("param").map(str::to_string).or(p).or(a.str("param").map(str::to_string)).context("edits need a param")?;
        let kt = |k: &str| -> Result<Option<Time>> { Ok(key_time(&app.project(), &seq, &t, e.time(k, app, &seq)?)) };
        let x = Edit { at: kt("at")?.with_context(|| format!("edits[{n}] needs at"))?, to: kt("to")?, raw: e.raw().clone() };
        match by.iter_mut().find(|b| b.0 == t && b.1 == param) {
            Some(b) => b.2.push(x),
            None => by.push((t, param, vec![x])),
        }
    }
    let now = app.project();
    let strict = crate::keyed::strict(a);
    let ((), info) = app.mutate(a, "Keyframes", |p| {
        for (t, param, edits) in &by {
            if edits.iter().any(|e| e.raw["remove"] != true) {
                crate::applies::check(p, &seq, t, param)?
            }
            let act = |ps: &mut ParamSet, s: SchemaRef, param: &str, i: usize, edits: &[&Edit]| -> Result<()> {
                let d = &s.defs[i];
                // values and handles in the number that is spoken (G-52a)
                let said = pn_model::spoken::of(s.id, param);
                edits.iter().for_each(|e| value::factor_like(s, param, &e.raw));
                let kept: Vec<Edit> = edits.iter().map(|e| Edit { at: e.at, to: e.to, raw: pn_model::spoken::keep_json(said, &e.raw) }).collect();
                let edits: Vec<&Edit> = kept.iter().collect();
                let edits = &edits[..];
                let before = ps.clone();
                let mut old: Vec<Keyframe> = ps.keys(param).map(|k| k.to_vec()).unwrap_or_default();
                for e in edits.iter().filter(|e| e.raw["add"].as_bool() == Some(true)) {
                    super::curves::opened(&mut old, e.at, tol)
                }
                let mut gone = vec![false; old.len()];
                let mut new: Vec<Keyframe> = vec![];
                for e in edits {
                    let flag = |k: &str| e.raw[k].as_bool() == Some(true);
                    let hit = old.iter().enumerate().filter(|(_, k)| (k.t - e.at).abs() <= tol).min_by_key(|(_, k)| (k.t - e.at).abs()).map(|x| x.0);
                    let mut k = match hit {
                        Some(h) => old[h],
                        None if flag("add") => Keyframe::vec(e.at, if old.is_empty() { current(&now, &seq, t, ps, s, i, e.at) } else { eval_around(&old, ps.around(param), e.at, d.ty.discrete()) }),
                        None => bail!("{param} has no keyframe there"),
                    };
                    if let (Some(h), false) = (hit, flag("copy")) {
                        gone[h] = true;
                    }
                    if flag("remove") {
                        continue;
                    }
                    k.t = e.to.unwrap_or(k.t);
                    match &value::vector(s, d, &e.raw["v"])? {
                        Value::Null => {}
                        Value::Array(c) => {
                            ensure!(c.len() <= d.ty.comps() && c.iter().all(|x| x.is_number() || x.is_null()), "{param}: expected up to {} numbers, not {}", d.ty.comps(), e.raw["v"]);
                            c.iter().enumerate().for_each(|(c, x)| if let Some(x) = x.as_f64() { k.v[c] = x as f32 });
                        }
                        v => {
                            value::named(d, v)?;
                            k.v = pn_model::params::parse_value(d, v)?
                        }
                    }
                    if !e.raw["v"].is_null() {
                        value::note(s, d, &k.v);
                    }
                    if let Some(i) = e.raw.get("interp").filter(|v| !v.is_null()) {
                        let to = serde_json::from_value(i.clone()).context(super::curves::INTERP)?;
                        super::curves::shaped(&mut k, hit.and_then(|h| old.get(h + 1)), to)
                    }
                    if !e.raw["ease"].is_null() {
                        k.ease = pn_model::params::parse_ease(&e.raw["ease"])?;
                        if !matches!(k.interp, Interp::Spline | Interp::Path) && e.raw.get("handles").is_none() {
                            k.interp = Interp::Bezier
                        }
                    }
                    if let Some(p) = e.raw["preset"].as_str() {
                        ensure!(["interp", "ease", "handles"].iter().all(|x| e.raw[*x].is_null()), "a preset is all of it: no interp, ease or handles beside it");
                        to_preset(&mut k, d, p)?
                    }
                    if let Some(h) = e.raw.get("handles").filter(|v| !v.is_null()) {
                        let ease = k.ease;
                        super::curves::set_handles(&mut k, hit.and_then(|h| old.get(h + 1)), d, h)?;
                        if e.raw["ease"].is_array() {
                            k.ease = ease
                        }
                    }
                    if let Some(on) = e.raw["enabled"].as_bool() {
                        k.off = !on
                    }
                    new.push(k);
                }
                let gone_at: Vec<usize> = (0..old.len()).filter(|i| gone[*i]).collect();
                crate::keyed::onto(param, &spoken(&seq, t), &old, &gone_at, &new, strict)?;
                // what was moved lies on top of what it lands on
                let mut all: Vec<Keyframe> = old.iter().zip(&gone).filter(|(k, g)| !**g && !new.iter().any(|n| n.t == k.t)).map(|x| *x.0).collect();
                all.extend(new);
                if all.is_empty() {
                    // the last one leaves its value
                    let keep = edits.iter().map(|e| e.at).min().unwrap_or_default();
                    ps.clear_keys(s, param, keep)
                } else {
                    ps.set_keys(s, param, all)?
                }
                crate::applies::later(&spoken(&seq, t), s, &before, ps, param);
                Ok(())
            };
            let r = with_axis(p, seq.id, t, param, |ps, s| {
                let Some(i) = s.find(param).filter(|_| !crate::applies::of_other_half(&seq, t, s, param)) else { return Ok(false) };
                let all: Vec<&Edit> = edits.iter().collect();
                if !ps.split(param) {
                    act(ps, s, param, i, &all)?;
                    return Ok(true);
                }
                // of the whole: what every axis has at these times
                let d = &s.defs[i];
                let has = |ps: &ParamSet, e: &Edit| ps.keys(param).is_some_and(|k| k.iter().any(|k| (k.t - e.at).abs() <= tol));
                ensure!(all.iter().all(|e| e.raw["add"] == true || has(ps, e)), "{param} has no keyframe there");
                for c in 0..d.ty.comps() {
                    let Some((mut one, table)) = ps.axis(s, i, c) else { continue };
                    let name = table.defs[0].id;
                    let mut own: Vec<Edit> = vec![];
                    for e in &all {
                        let there = one.keys(name).is_some_and(|k| k.iter().any(|k| (k.t - e.at).abs() <= tol));
                        let mut raw = e.raw.clone();
                        for k in ["v", "handles"] {
                            if let Some(x) = raw.get(k).filter(|x| !x.is_null()).cloned() {
                                raw[k] = axis_json(&value::vector(s, d, &x).unwrap_or(x), c)
                            }
                        }
                        if there || raw["add"] == true && !(e.raw["v"].is_array() && raw["v"].is_null()) {
                            own.push(Edit { at: e.at, to: e.to, raw });
                            continue;
                        }
                        if e.raw["remove"] == true {
                            continue;
                        }
                        // an axis that has none there, and is told where to be: it gets one there (without any keyframe its number is it), what it does elsewhere stays
                        let v = value::vector(s, d, &raw["v"])?;
                        let v = v.as_f64().or_else(|| v[0].as_f64()).map(|v| v as f32);
                        let there = e.to.unwrap_or(e.at);
                        if let Some(v) = v.filter(|v| (v - one.value(table, name, there)[0]).abs() > 1e-4) {
                            if one.keys(name).is_some() {
                                value::warn(format!("{name} had no keyframe there and has one now"));
                                raw["add"] = json!(true);
                                own.push(Edit { at: there, to: None, raw });
                                continue;
                            }
                            value::warn(format!("{name} has no keyframes, its value is {v} now"));
                            value::put(&mut one, table, name, [v, 0.0, 0.0, 0.0], None)?;
                            ps.put_axis(s, i, c, &one)?;
                        }
                        if raw["handles"].as_object().is_some_and(|o| o.values().any(|v| !v.is_null())) {
                            value::warn(format!("{name} has no keyframe there: its handles were left out"))
                        }
                    }
                    if !own.is_empty() {
                        act(&mut one, table, name, 0, &own.iter().collect::<Vec<_>>())?;
                        ps.put_axis(s, i, c, &one)?
                    }
                }
                Ok(true)
            })?;
            ensure!(r.iter().any(|x| *x), "{}", unknown(&seq, t, param));
            let moved: Vec<f64> = edits.iter().filter(|e| e.raw["remove"] != true).filter_map(|e| e.to.or((e.raw["add"] == true).then_some(e.at))).map(|t| t.secs()).collect();
            outside(&seq, t, param, &moved);
        }
        Ok(())
    })?;
    Ok(info.into())
}
/// Keyframes further apart or closer together, counted from one place of the timeline and on its frames: `edit` with the times that they get.
fn scale_keys(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let (factor, place) = (a.f64("factor"), a.str("around"));
    let factor = factor.context("op=scale needs factor: 2 = twice as far apart")?;
    let mut list: Vec<Value> = a.list("edits");
    ensure!(!list.is_empty(), "op=scale needs edits: which keyframes, [{{target, param, at}}]");
    let mut at = vec![];
    for (n, e) in list.iter().enumerate() {
        let (text, time) = (json!({"type": "string"}), json!({"type": ["string", "number"]}));
        let e = Args::new(crate::check::members(&format!("edits[{n}]"), json!({"target": text, "param": text, "at": time}), e)?)?;
        at.push(e.time("at", app, &seq)?.with_context(|| format!("edits[{n}] needs at"))?);
    }
    let (first, last) = (*at.iter().min().expect("not empty"), *at.iter().max().expect("not empty"));
    let around = match place {
        None | Some("start") => first,
        Some("end") => last,
        Some("middle") => first + (last - first) / 2,
        _ => a.need_time("around", app, &seq)?,
    };
    for (e, t) in list.iter_mut().zip(&at) {
        let to = seq.rate.snap(around + (*t - around).mul_f64(factor));
        ensure!(to >= Time::ZERO, "a keyframe would be before the start of the timeline");
        e["to"] = json!(to.secs());
    }
    let mut args = a.raw().clone();
    if let Some(o) = args.as_object_mut() {
        o.retain(|k, _| !["factor", "around"].contains(&k.as_str()));
        o.insert("op".into(), json!("edit"));
        o.insert("edits".into(), Value::Array(list));
    }
    edit_keys(app, &Args::new(args)?)
}
/// What keyframes of clips do when these are trimmed or get another speed.
fn policy(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let mode = a.str("mode").context("mode is required: content, edges or stretch")?;
    let go = match mode {
        "content" => KeysGo::Content,
        "edges" => KeysGo::Edges,
        "stretch" => KeysGo::Stretch,
        _ => bail!("mode is content, edges or stretch, not '{mode}'"),
    };
    let clips = Args::new(json!({"clips": a.get("target").context("target is required: a clip (clip:12) or a selector")?}))?.need_clips("clips", app, &seq)?;
    let (_, info) = app.mutate(a, "Keyframe policy", |p| {
        for c in &clips {
            p.clip_mut(seq.id, *c)?.keys_go = go
        }
        Ok(())
    })?;
    Ok(with(info, json!({"clips": clips.iter().map(|c| cid(*c)).collect::<Vec<_>>(), "mode": mode})).into())
}
fn keyframe(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "edit" => return edit_keys(app, a),
        "scale" => return scale_keys(app, a),
        "reverse" => return super::key_tables::reverse(app, a),
        "sheet" => return super::key_tables::sheet(app, a),
        "auto" => return super::auto_key::auto(app, a),
        "record" => return super::auto_key::record(app, a),
        "policy" => return policy(app, a),
        "expression" => return super::formulas::expression(app, c, a),
        "modifier" => return super::formulas::modifier(app, c, a),
        "measure" => return super::formulas::measured(app, c, a),
        _ => {}
    }
    let seq = app.seq(a)?;
    let t = resolve(app, &seq, a.need("target")?)?;
    if a.str("param") == Some(super::warp_marks::PARAM) && matches!(t, Target::Clip(_)) {
        return super::warp_marks::run(app, a, &seq, &t);
    }
    let at = a.time("at", app, &seq)?;
    if !matches!(a.op(), "list" | "clear" | "smooth" | "separate" | "join") {
        timed(&app.project(), &seq, &t, at)?
    }
    let kt = key_time(&app.project(), &seq, &t, at);
    if a.get("param").is_none() && matches!(t, Target::Node(..)) {
        let interp: Option<Interp> = a.str("interp").map(|s| serde_json::from_value(json!(s))).transpose().context(super::curves::INTERP)?;
        return super::shape_keys::whole(app, a, &seq, &t, kt, interp);
    }
    let param = a.need("param")?.to_string();
    if let ("add", true) = (a.op(), matches!((&t, param.as_str()), (Target::Node(..), "curve_shape") | (Target::Window(_), "shape"))) {
        ensure!(["value", "v", "vec"].iter().all(|k| a.get(k).is_none()), "{param} is no number: a key holds what is there at that moment (grade op=set_curve at=, grade_node op=window_set at= change it)");
        let k = kt.with_context(|| no_time(a.get("at").is_some()))?;
        return super::shape_keys::add(app, a, &seq, &t, k, a.str("interp") == Some("hold"));
    }
    let tol = Time(seq.rate.frame_dur().0 / 2);
    let op = a.op();
    if op == "list" {
        let mut p = to_read(&app.project(), seq.id, &t);
        let mut known = false;
        let v: Vec<Value> = with_axis(&mut p, seq.id, &t, &param, |ps, s| {
            known |= s.find(&param).is_some();
            Ok(if s.find(&param).is_some() && !crate::applies::of_other_half(&seq, &t, s, &param) {
                let mut v = ps.to_view(s, None);
                pn_model::spoken::show_json(pn_model::spoken::of(s.id, &param), &v[&param].take())
            } else {
                Value::Null
            })
        })?
        .into_iter()
        .filter(|v| !v.is_null())
        .collect();
        ensure!(known, "{}", unknown(&seq, &t, &param));
        return Ok(json!({"param": param, "value": v.into_iter().next()}).into());
    }
    let interp: Option<Interp> = a.str("interp").map(|s| serde_json::from_value(json!(s))).transpose().context(super::curves::INTERP)?;
    let handles = a.get("handles").filter(|v| !v.is_null());
    let preset = a.str("preset");
    let ease: Option<[f32; 4]> = a
        .get("ease")
        .and_then(|e| e.as_array())
        .map(|e| std::array::from_fn(|i| e.get(i).and_then(|x| x.as_f64()).unwrap_or(EASE_DEFAULT[i] as f64) as f32));
    let project = app.project();
    let to = a.time("to", app, &seq)?;
    timed(&project, &seq, &t, to)?;
    let to = key_time(&project, &seq, &t, to);
    let strict = crate::keyed::strict(a);
    let none_there = |k: Time, keys: &[Keyframe]| crate::there::no_key(&param, k, keys, clip_of(&seq, &t).map(|c| (&*seq, &**c)));
    let mut straight = 0;
    let (hit, info) = app.mutate(a, &format!("Keyframe {op}"), |p| {
        if matches!(op, "add" | "ease") {
            crate::applies::check(p, &seq, &t, &param)?
        }
        let mut act = |ps: &mut ParamSet, s: SchemaRef, param: &str, i: usize, op: &str, handles: Option<&Value>| -> Result<()> {
            // (handles are steps of the number that is spoken)
            let handles = handles.map(|h| pn_model::spoken::keep_json(pn_model::spoken::of(s.id, param), &json!({"handles": h}))["handles"].clone());
            let handles = handles.as_ref();
            match op {
                "separate" => ps.separate(s, param)?,
                "join" => straight += ps.unite(s, param)?,
                "add" | "add_plain" => {
                    let k = kt.with_context(|| no_time(a.get("at").is_some()))?;
                    // a key of its own, then the value as param_set writes it
                    let now = current(&project, &seq, &t, ps, s, i, k);
                    ps.add_key(s, param, Keyframe::vec(k, now))?;
                    if let Some(v) = a.get("value").map(|v| v.get("v").unwrap_or(v)).or(a.get("v")).or(a.get("vec")) {
                        value::set(ps, s, param, &value::kept_of(s, param, v), Some(k), Some(&seq))?
                    }
                    if op == "add" && (interp.is_some() || ease.is_some() || handles.is_some() || preset.is_some()) {
                        ease_key(ps, s, param, k, tol, interp, ease, handles, preset)?
                    }
                }
                "remove" => {
                    let k = kt.with_context(|| no_time(a.get("at").is_some()))?;
                    let keys = ps.keys(param).map(|k| k.to_vec()).unwrap_or_default();
                    if !ps.remove_key(param, k, tol) {
                        return Err(none_there(k, &keys));
                    }
                }
                "clear" => ps.clear_keys(s, param, kt.unwrap_or_default()),
                "move" => {
                    let (k, n) = (kt.with_context(|| no_time(a.get("at").is_some()))?, to.context("to is required")?);
                    let mut ks: Vec<Keyframe> = ps.keys(param).map(|k| k.to_vec()).unwrap_or_default();
                    let i = nearest_key(&ks, k, tol).ok_or_else(|| none_there(k, &ks))?;
                    let moved = Keyframe { t: n, ..ks[i] };
                    crate::keyed::onto(param, &spoken(&seq, &t), &ks, &[i], &[moved], strict)?;
                    // what was moved lies on top of what it lands on
                    ks.remove(i);
                    ks.push(moved);
                    ps.set_keys(s, param, ks)?
                }
                "loop" => {
                    use pn_model::Again;
                    let side = a.str("side").unwrap_or("both");
                    let how = Again::of(a.need("mode")?).context("mode is loop, ping_pong, relative or stay")?;
                    let on = ps.keys(param).map(|k| k.iter().filter(|k| !k.off).count()).unwrap_or_default();
                    ensure!(on > 1 || how == Again::Stay, "{param} has nothing that could be repeated: it needs two keyframes");
                    let mut around = ps.around(param);
                    if side != "after" {
                        around.before = how
                    }
                    if side != "before" {
                        around.after = how
                    }
                    ps.set_around(s, param, around)?
                }
                "smooth" => {
                    let mut ks: Vec<Keyframe> = ps.keys(param).map(|k| k.to_vec()).unwrap_or_default();
                    ensure!(ks.len() > 1, "{param} has no curve: it needs two keyframes");
                    ensure!(!s.defs[i].ty.discrete(), "{param} has steps: no curve goes between them");
                    let path = a.bool("path").unwrap_or(false);
                    ensure!(!path || s.defs[i].ty.comps() > 1, "{param} is one number: a path needs a place");
                    let times: Vec<Time> = ks.iter().map(|k| k.t).collect();
                    if let Some(k) = kt.filter(|k| !times.iter().any(|t| (*t - *k).abs() <= tol)) {
                        return Err(none_there(k, &ks));
                    }
                    let one = kt.and_then(|k| nearest_key(&ks, k, tol));
                    pn_model::curves::smooth(&mut ks, |n| one.is_none_or(|i| i == n), path);
                    ps.set_keys(s, param, ks)?
                }
                _ => {
                    let k = kt.with_context(|| no_time(a.get("at").is_some()))?;
                    let keys = ps.keys(param).map(|k| k.to_vec()).unwrap_or_default();
                    if !keys.iter().any(|x| (x.t - k).abs() <= tol) {
                        return Err(none_there(k, &keys));
                    }
                    ease_key(ps, s, param, k, tol, interp, ease, handles, preset)?
                }
            }
            Ok(())
        };
        let r = with_axis(p, seq.id, &t, &param, |ps, s| {
            let Some(i) = s.find(&param).filter(|_| !crate::applies::of_other_half(&seq, &t, s, &param)) else { return Ok(false) };
            let before = ps.clone();
            let shaped = interp.is_some() || ease.is_some() || handles.is_some() || preset.is_some();
            if ps.split(&param) && (matches!(op, "move" | "smooth" | "ease") || op == "add" && shaped) {
                // of the whole: what every axis has there
                if op == "add" {
                    act(ps, s, &param, i, "add_plain", None)?
                }
                let mut any = false;
                for c in 0..s.defs[i].ty.comps() {
                    let Some((mut one, table)) = ps.axis(s, i, c) else { continue };
                    let name = table.defs[0].id;
                    let at_it = |k: &Keyframe| kt.is_some_and(|t| (k.t - t).abs() <= tol);
                    let own = handles.map(|h| axis_json(h, c));
                    if !one.keys(name).is_some_and(|k| k.iter().any(at_it) || op == "smooth" && kt.is_none() && k.len() > 1) {
                        if own.as_ref().is_some_and(|h| h.as_object().is_some_and(|o| o.values().any(|v| !v.is_null()))) {
                            value::warn(format!("{name} has no keyframe there: its handles were left out"))
                        }
                        continue;
                    }
                    act(&mut one, table, name, 0, if op == "add" { "ease" } else { op }, own.as_ref())?;
                    ps.put_axis(s, i, c, &one)?;
                    any = true
                }
                if !any {
                    let keys = ps.keys(&param).map(|k| k.to_vec()).unwrap_or_default();
                    return Err(none_there(kt.unwrap_or_default(), &keys));
                }
            } else {
                act(ps, s, &param, i, op, handles)?
            }
            if op == "add" {
                crate::applies::later(&spoken(&seq, &t), s, &before, ps, &param)
            }
            Ok(true)
        })?;
        ensure!(r.iter().any(|x| *x), "{}", unknown(&seq, &t, &param));
        if let ("add" | "move", Some(k)) = (op, if op == "move" { to } else { kt }) {
            outside(&seq, &t, &param, &[k.secs()])
        }
        Ok(true)
    })?;
    let _ = hit;
    let mut info = info;
    if op == "join" {
        info["straight"] = json!(straight)
    }
    Ok(info.into())
}
#[allow(clippy::too_many_arguments)]
/// Keys may lie closer to each other than frames do.
fn nearest_key(ks: &[Keyframe], t: Time, tol: Time) -> Option<usize> {
    ks.iter().enumerate().filter(|(_, x)| (x.t - t).abs() <= tol).min_by_key(|(_, x)| (x.t - t).abs()).map(|(n, _)| n)
}
fn ease_key(ps: &mut ParamSet, s: SchemaRef, id: &str, k: Time, tol: Time, interp: Option<Interp>, ease: Option<[f32; 4]>, handles: Option<&Value>, preset: Option<&str>) -> Result<()> {
    let mut ks: Vec<Keyframe> = ps.keys(id).map(|k| k.to_vec()).unwrap_or_default();
    let n = nearest_key(&ks, k, tol).context("no keyframe there")?;
    let next = ks.get(n + 1).copied();
    let x = &mut ks[n];
    if let Some(i) = interp {
        let (old, side) = (x.ease, x.interp.is_course());
        super::curves::shaped(x, next.as_ref(), i);
        // (a side is no handle)
        if !i.is_free() && !i.is_course() && !side {
            x.ease = old
        }
    }
    if let Some(e) = ease {
        x.ease = e;
        if !matches!(x.interp, Interp::Spline | Interp::Path) && handles.is_none() {
            x.interp = Interp::Bezier
        }
    }
    if let Some(h) = handles {
        super::curves::set_handles(x, next.as_ref(), s.def(id).context("parameter")?, h)?;
        if let Some(e) = ease {
            x.ease = e
        }
    }
    if let Some(p) = preset {
        to_preset(x, s.def(id).context("parameter")?, p)?
    }
    ps.set_keys(s, id, ks)
}
/// The interpolations of keyframes.
const INTERPS: &[&str] = &["linear", "hold", "bezier", "spline", "path", "bounce", "elastic", "spring"];
/// An ease by its name on the segment after a key. A motion path stays one: the ease is the progress along it.
fn to_preset(k: &mut Keyframe, d: &ParamDef, name: &str) -> Result<()> {
    let (i, ease) = pn_model::curves::preset(name).with_context(|| format!("preset '{name}': one of {}", pn_model::curves::PRESETS.join(", ")))?;
    ensure!(!d.ty.discrete() || matches!(i, Interp::Linear | Interp::Hold), "{} has steps: it has no ease", d.id);
    if k.interp == Interp::Path && i == Interp::Bezier {
        k.ease = ease;
        return Ok(());
    }
    ensure!(k.interp != Interp::Path || !i.is_course(), "{} follows a motion path: {name} has no progress along one", d.id);
    (k.interp, k.ease, k.h) = (i, ease, Default::default());
    Ok(())
}
/// What has effects: what an address means, the timeline by its name, and a grade group where the mixer has no group of that number.
pub(super) fn fx_owner(app: &App, seq: &Sequence, s: &str) -> Result<Target> {
    if s == "timeline" || s == "timeline:active" {
        return Ok(Target::Timeline(seq.id));
    }
    if let Some(g) = s.strip_prefix("group:").and_then(|x| x.parse::<Id>().ok()) {
        if let Some(x) = app.project().groups.iter().find(|x| x.id == g) {
            return Ok(Target::Group(x.id));
        }
    }
    let t = resolve(app, seq, s)?;
    if let Target::Timeline(id) = t {
        ensure!(id == seq.id, "{s} is not the timeline of this call: give timeline={s} too");
    }
    Ok(t)
}
fn fx(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let op = a.op();
    if matches!(op, "pip" | "collage") {
        return super::collage::run(app, a);
    }
    if op == "measure" {
        return super::found::run(app, c, a);
    }
    match op {
        "sample" => return super::screen::run(app, a),
        "stamp" => return super::vision::mend::stamp(app, a),
        "dead_pixels" => return super::vision::mend::dead_pixels(app, c, a),
        "repair" => return super::vision::mend::repair(app, a),
        "graphic" => return super::vision::mend::graphic(app, a),
        _ => {}
    }
    if super::plug::OPS.contains(&op) {
        return super::plug::run(app, c, a);
    }
    if op == "add" && a.str("type").is_some_and(|t| t == "template" || t.starts_with("template:")) {
        return super::title_templates::effect_add(app, a);
    }
    ensure!(op != "add" || a.get("media").is_none(), "media goes with a template");
    // what is drawn about a place of the frame cannot go round
    if let Some(s) = a.str("type").filter(|_| op == "add").and_then(pn_model::schemas::video_fx).filter(|s| pn_model::around::SEAM.contains(&s.id)) {
        if app.seq(a).is_ok_and(|q| q.sphere) {
            crate::value::warn(format!("{}: it is drawn about places of the frame, not of everything around: in this 360 timeline it ends at the seam behind", s.id))
        }
    }
    // a shader that a person wrote: into the library, then as any effect
    let shader;
    let a = match op == "add" && a.str("type") == Some(super::plug::SHADER) {
        true => {
            let mut v = a.raw().clone();
            v["type"] = json!(super::plug::shader(app, a)?);
            shader = Args::new(v)?;
            &shader
        }
        false => {
            ensure!(op != "add" || a.get("path").is_none(), "path goes with type=shader");
            a
        }
    };
    if op == "list" && a.get("type").is_some() {
        return Ok(super::plug::get(a.need("type")?)?.into());
    }
    if op == "add" && a.str("type") == Some(pn_model::graphics::MAGNIFIER) {
        return super::graphics::magnify(app, a);
    }
    if op == "list" && a.get("target").is_none() && a.get("clips").is_none() {
        let t = a.str("text").unwrap_or("").to_ascii_lowercase();
        let f = |l: &'static [ParamSchema], k: &str| {
            l.iter().filter(|s| t.is_empty() || s.id.contains(&t) || s.en.to_ascii_lowercase().contains(&t) || s.zh.contains(&t) || s.category.contains(&t)).map(|s| json!({"type": s.id, "name": s.en, "name_zh": s.zh, "category": s.category, "kind": k, "params": if t.is_empty() { json!(s.defs.iter().map(|d| d.id).collect::<Vec<_>>()) } else { json!(s.defs.iter().map(|d| describe(s, d)).collect::<Vec<_>>()) }})).collect::<Vec<_>>()
        };
        let mut o = json!({"video": f(schemas::VIDEO_FX, "video"), "audio": f(schemas::AUDIO_FX, "audio")});
        let plugs = super::plug::list(&t);
        if !plugs.is_empty() {
            o["plug_ins"] = json!(plugs)
        }
        pn_audio::au::load_known();
        pn_audio::vst3::load_known();
        let units: Vec<Value> = pn_model::plugins::all().into_iter().filter(|s| pn_model::plugins::hosted(s.id) && (t.is_empty() || s.id.contains(&t) || s.en.to_ascii_lowercase().contains(&t))).map(|s| json!({"type": s.id, "name": s.en, "kind": "audio", "params": s.defs.len()})).collect();
        o["audio_units"] = json!(units);
        // OpenFX plug-ins that were looked at (openfx op=list looks at the folders)
        let ofx: Vec<Value> = pn_model::plugins::all().into_iter().filter(|s| s.id.starts_with(pn_model::plugins::OFX) && (t.is_empty() || s.id.to_ascii_lowercase().contains(&t) || s.en.to_ascii_lowercase().contains(&t))).map(|s| json!({"type": s.id, "name": s.en, "kind": "video", "params": s.defs.len()})).collect();
        if !ofx.is_empty() {
            o["openfx"] = json!(ofx)
        }
        // what is asked for may be a parameter of every track instead of an effect
        let near: Vec<&str> = schemas::track_audio().defs.iter().filter(|d| !t.is_empty() && (d.id.contains(&t) || d.en.to_ascii_lowercase().contains(&t) || d.zh.contains(&t) || t.starts_with("duck") && d.id.starts_with("duck"))).map(|d| d.id).collect();
        if !near.is_empty() {
            o["track_parameters"] = json!(near);
            o["note"] = json!(format!("every audio track has these without an effect: param_set(target=track:A2, values={{\"{}\": ...}})", near[0]));
        }
        return Ok(o.into());
    }
    let seq = app.seq(a)?;
    let sid = seq.id;
    let mut tg: Vec<Target> = a.clips("clips", app, &seq)?.into_iter().map(Target::Clip).collect();
    if let Some(t) = a.str("target") {
        tg.push(fx_owner(app, &seq, t)?);
        if matches!(op, "list" | "clear") {
            ensure!(matches!(tg.last(), Some(Target::Clip(_) | Target::Track(_) | Target::Master | Target::Bus(_) | Target::Timeline(_) | Target::Group(_))), "'{t}' has no effects: clips, tracks, buses, master, the timeline and grade groups have them");
        }
    }
    ensure!(op != "clear" || !tg.is_empty(), "give target or clips");
    if op == "list" {
        let p = app.project();
        let one = |e: &Effect| json!({"fx": format!("fx:{}", e.id), "type": e.kind, "enabled": e.enabled, "values": fx_schema_in(&e.kind, is_audio_fx(&p, sid, e.id)).map(|s| e.params.to_view(s, None)).unwrap_or(Value::Null)});
        return Ok(json!({"effects": tg.iter().map(|t| match t { Target::Clip(c) => seq.clip(*c).map(|c| json!({"clip": cid(c.id), "video": c.fx.iter().map(one).collect::<Vec<_>>(), "audio": c.afx.iter().map(one).collect::<Vec<_>>()})).unwrap_or(Value::Null), Target::Track(t) => seq.track(*t).map(|t| if t.kind == TrackKind::Video { json!({"track": seq.track_label(t.id), "video": t.fx.iter().map(one).collect::<Vec<_>>()}) } else { json!({"track": seq.track_label(t.id), "audio": t.afx.iter().map(one).collect::<Vec<_>>()}) }).unwrap_or(Value::Null), Target::Timeline(_) => json!({"timeline": format!("timeline:{}", seq.id), "video": seq.fx.iter().map(one).collect::<Vec<_>>()}), Target::Group(g) => p.groups.iter().find(|x| x.id == *g).map(|x| json!({"group": format!("group:{}", x.id), "video": x.fx.iter().map(one).collect::<Vec<_>>()})).unwrap_or(Value::Null), Target::Bus(b) => seq.bus(*b).map(|b| json!({"bus": seq.bus_label(b.id), "audio": b.afx.iter().map(one).collect::<Vec<_>>()})).unwrap_or(Value::Null), _ => json!({"master": seq.master_fx.iter().map(one).collect::<Vec<_>>()}) }).collect::<Vec<_>>()}).into());
    }
    let mut fids: Vec<Id> = a.opt_id("fx")?.into_iter().collect();
    for f in a.strings("fxs") {
        fids.push(f.strip_prefix("fx:").unwrap_or(&f).parse().with_context(|| format!("bad effect id '{f}'"))?)
    }
    let index = a.i64("index");
    // a preset of one's own is what it was made from, with its values; what the call gives goes over them
    let own = match a.str("type").filter(|t| op == "add" && (t.starts_with("own:") || schemas::fx_preset(t.trim_start_matches("fx:")).is_some())) {
        None => None,
        Some(t) => Some(pn_engine::library::shelf().own(&if t.contains(':') { t.to_string() } else { format!("fx:{t}") }).filter(|o| matches!(o.kind.as_str(), "fx" | "afx")).cloned().with_context(|| format!("there is no preset {t} of an effect; library(op=list, kind=fx or afx) lists one's own"))?),
    };
    if let Some(o) = &own {
        super::library::used(o)
    }
    if op == "add" {
        match &own {
            None => super::plugins::prepare(a.need("type")?)?,
            Some(o) => o.stack().iter().try_for_each(|x| super::plugins::prepare(&x.base))?,
        }
    }
    // (a network that changes apparent ages: refused where there is none, taken in the same step where the project has none)
    let aged = match a.str("type") {
        Some(super::face_age::KIND) if op == "add" && own.is_none() && a.str("domain") != Some("audio") => Some(super::face_age::network(app)?),
        _ => None,
    };
    let styled = match a.str("type") {
        Some(super::styles::KIND) if op == "add" && own.is_none() && a.str("domain") != Some("audio") => Some(super::styles::model(app)?),
        _ => None,
    };
    let shelf = pn_engine::library::shelf();
    let (r, info) = app.mutate(a, &format!("Effect {op}"), |p| {
        if op == "add" {
            let kind = own.as_ref().map_or(a.need("type")?, |o| &o.base);
            fx_schema(kind)?;
            ensure!(!tg.is_empty(), "give target or clips");
            let new_here = aged.is_some() && super::face_age::first(p, sid, &tg);
            let (mut out, mut left, mut begins) = (vec![], vec![], None);
            for t in &tg {
                let audio = a.str("domain").map_or_else(|| hears(p, sid, t), |d| d == "audio") && schemas::audio_fx(kind).is_some();
                if let Some(o) = own.as_ref().filter(|o| audio != (o.kind == "afx")) {
                    bail!("{} '{}' is a preset of {}; nothing was done", o.key(), o.name, if o.kind == "afx" { "a sound effect, and that is a picture" } else { "a picture effect, and that is sound" })
                }
                // what it starts with, when one of one's own presets is its default
                let of = format!("{}:{kind}", if audio { "afx" } else { "fx" });
                let default = shelf.default_of(&of).filter(|_| own.is_none());
                if let Some(o) = default {
                    super::library::used_by_default(&of, o)
                }
                let stack = match own.as_ref().or(default) {
                    Some(o) => o.stack(),
                    None => vec![pn_engine::library::Part { base: kind.into(), ..Default::default() }],
                };
                begins = default.map(|o| o.key()).or(begins);
                // keyframes of a preset count from the beginning of what is seen of the clip
                let from = match t {
                    Target::Clip(c) => p.seq(sid).and_then(|s| s.clip(*c)).map_or(Time::ZERO, |c| c.local_time(c.start)),
                    _ => Time::ZERO,
                };
                let single = stack.len() == 1;
                let mut draft = vec![];
                for x in &stack {
                    if !audio && schemas::video_fx(&x.base).is_none() && schemas::audio_fx(&x.base).is_some() {
                        // one of sound where there are pictures only: that says why
                        put_fx(p, sid, t, Effect::new(0, &x.base), audio, None)?
                    }
                    let s = fx_schema_in(&x.base, audio)?;
                    let mut e = super::library::effect_of(p, x, audio, from)?;
                    if own.is_none() && default.is_none() {
                        if pn_model::plugins::hosted(&x.base) {
                            pn_audio::au::fresh(&x.base, &mut e.params)?
                        }
                        schemas::begin(&x.base, &mut e.params)
                    }
                    if let Some(v) = a.get("values").and_then(|v| v.as_object()).filter(|v| !v.is_empty()) {
                        ensure!(single, "values: a stack of {} effects has its own; set one of them with param_set(target=fx:<id>)", stack.len());
                        for (k, x) in v {
                            let item = if kind == pn_audio::ir::KIND && k == "ir" { Some(crate::responses::of_item(p, x)?) } else { None };
                            value::set(&mut e.params, s, k, item.as_ref().unwrap_or(x), None, p.seq(sid).map(|q| &**q))?
                        }
                    }
                    draft.push(e)
                }
                for (k, e) in draft.into_iter().enumerate() {
                    let id = e.id;
                    match put_fx(p, sid, t, e, audio, index.map(|i| (i, k))) {
                        Ok(()) => {
                            crate::ducking::fx_key(p, sid, id)?;
                            out.push(format!("fx:{id}"))
                        }
                        Err(e) => {
                            left.push(e);
                            break;
                        }
                    }
                }
            }
            elsewhere_only(out.len(), left)?;
            let mut o = json!({"fx": out});
            if let Some(k) = begins {
                o["default"] = json!(k)
            }
            if let Some(t) = &aged {
                super::face_age::taken(p, t, new_here, &mut o)
            }
            if let Some(t) = &styled {
                super::styles::taken(p, t, &mut o)
            }
            return Ok(o);
        }
        if op == "clear" {
            for t in &tg {
                match t {
                    Target::Clip(c) => {
                        let c = p.clip_mut(sid, *c)?;
                        c.fx.clear();
                        c.afx.clear()
                    }
                    Target::Track(t) => {
                        let t = p.track_mut(sid, *t)?;
                        t.afx.clear();
                        t.fx.clear()
                    }
                    Target::Timeline(_) => p.seq_mut(sid)?.fx.clear(),
                    Target::Group(g) => p.groups.iter_mut().find(|x| x.id == *g).context("no such group")?.fx.clear(),
                    Target::Master => p.seq_mut(sid)?.master_fx.clear(),
                    Target::Bus(b) => p.seq_mut(sid)?.bus_mut(*b).context("no such bus")?.afx.clear(),
                    _ => {}
                }
            }
            return Ok(Value::Null);
        }
        ensure!(!fids.is_empty(), "fx is required (fx:88)");
        if matches!(op, "move" | "copy") {
            ensure!(!tg.is_empty(), "give target or clips");
            let (mut out, mut left) = (vec![], vec![]);
            let mut on_the_way = vec![];
            for id in &fids {
                let mut src = None;
                let sound = is_audio_fx(p, sid, *id);
                with_fx(p, sid, *id, |l, i| src = Some(l[i].clone()))?;
                let src = src.context("fx")?;
                // what no target takes stays where it is
                let mut draft = p.clone();
                let refused: Vec<AnyError> = tg.iter().filter_map(|t| put_fx(&mut draft, sid, t, src.clone(), sound, None).err()).collect();
                if refused.len() == tg.len() {
                    left.extend(refused);
                    continue;
                }
                if op == "move" {
                    with_fx(p, sid, *id, |l, i| {
                        l.remove(i);
                    })?;
                }
                on_the_way.push((src, sound))
            }
            // the place is one among those that stay
            for (k, (src, sound)) in on_the_way.into_iter().enumerate() {
                for t in &tg {
                    let mut e = src.clone();
                    if op == "copy" || tg.len() > 1 {
                        e.id = p.new_id();
                    }
                    pn_model::copies::of(src.id, e.id);
                    let name = format!("fx:{}", e.id);
                    match put_fx(p, sid, t, e, sound, index.map(|i| (i, k))) {
                        Ok(()) => out.push(name),
                        Err(e) => left.push(e),
                    }
                }
            }
            elsewhere_only(out.len(), left)?;
            return Ok(json!({"fx": out}));
        }
        ensure!(op != "reorder" || index.is_some(), "index is required: the new place, 0 = first");
        for id in &fids {
            let mut wrong = None;
            with_fx(p, sid, *id, |l, i| match op {
                "remove" => {
                    l.remove(i);
                }
                "enable" => l[i].enabled = true,
                "disable" => l[i].enabled = false,
                "reset" => {
                    (l[i].params, l[i].light) = (Default::default(), None);
                    let e = &mut l[i];
                    schemas::begin(&e.kind, &mut e.params)
                }
                _ => {
                    let e = l.remove(i);
                    match crate::reasons::place("index", index.unwrap_or(0), l.len()) {
                        Ok(k) => l.insert(k, e),
                        Err(why) => wrong = Some(why),
                    }
                }
            })?;
            if let Some(e) = wrong {
                return Err(e);
            }
        }
        Ok(Value::Null)
    })?;
    Ok(with(info, r).into())
}
/// Of several targets (a picture and its linked sound) those take an effect that it applies to; the others are told. None: an error.
fn elsewhere_only(done: usize, left: Vec<AnyError>) -> Result<()> {
    let n = left.len();
    match left.into_iter().next() {
        None => Ok(()),
        Some(e) if done == 0 => Err(e),
        Some(e) => {
            value::warn(format!("{n} of {} targets did not get it: {e:#}", done + n));
            Ok(())
        }
    }
}
/// Adds an effect to a clip, a track or the master, at a place or at the end. The place counts for the first of several, the others follow it.
fn put_fx(p: &mut Project, sid: Id, t: &Target, e: Effect, audio: bool, index: Option<(i64, usize)>) -> Result<()> {
    let video = !audio && schemas::video_fx(&e.kind).is_some();
    // what was measured of a clip is nothing to a track
    let e = if matches!(t, Target::Clip(_)) { e } else { Effect { light: None, ..e } };
    let put = |l: &mut Vec<Effect>, e: Effect| -> Result<()> {
        let at = match index {
            None => l.len(),
            Some((i, 0)) => crate::reasons::place("index", i, l.len())?,
            Some((i, k)) => (i.max(0) as usize + k).min(l.len()),
        };
        l.insert(at, e);
        Ok(())
    };
    match t {
        Target::Clip(id) => {
            let s = p.seq(sid).context("no timeline")?;
            let (track, _, c) = s.find(*id).context("no such clip")?;
            let on_sound = track.kind == TrackKind::Audio;
            // where it would be heard or seen instead
            let partner = |k: TrackKind| s.tracks().filter(|t| t.kind == k).flat_map(|t| &t.clips).find(|x| c.link != 0 && x.link == c.link).map(|x| format!("clip:{}", x.id));
            if video && on_sound {
                bail!("{} is an effect for pictures, clip:{id} on {} is sound{}", e.kind, s.track_label(track.id), partner(TrackKind::Video).map_or(String::new(), |c| format!(": its picture is {c}")))
            }
            if !video && !on_sound {
                bail!("{} is an effect for sound, clip:{id} on {} is a picture{}", e.kind, s.track_label(track.id), partner(TrackKind::Audio).map_or(": add it to a clip on an audio track, a track (track:A1) or the master".into(), |c| format!(": its sound is {c}")))
            }
            let c = p.clip_mut(sid, *id)?;
            if video { put(&mut c.fx, e)? } else { put(&mut c.afx, e)? }
        }
        Target::Track(t) => {
            let s = p.seq(sid).context("no timeline")?;
            let k = s.track(*t).context("no such track")?.kind;
            if video {
                ensure!(k == TrackKind::Video, "{} is an effect for pictures, {} is a track of {}", e.kind, s.track_label(*t), if k == TrackKind::Audio { "sound" } else { "subtitles" });
                return put(&mut p.track_mut(sid, *t)?.fx, e);
            }
            if k != TrackKind::Audio {
                let a: Vec<String> = s.audio.iter().map(|t| s.track_label(t.id)).collect();
                bail!("{} is an effect for sound, and track:{} is a {} track: the sound is on {}", e.kind, s.track_label(*t), if k == TrackKind::Subtitle { "subtitle" } else { "picture" }, if a.is_empty() { "no track yet".into() } else { a.join(", ") })
            }
            put(&mut p.track_mut(sid, *t)?.afx, e)?
        }
        Target::Master => {
            ensure!(!video, "{} is an effect for pictures, the master is sound: target=timeline puts it on the whole picture", e.kind);
            put(&mut p.seq_mut(sid)?.master_fx, e)?
        }
        Target::Bus(b) => {
            ensure!(!video, "{} is an effect for pictures, a bus is sound: clips, video tracks, the timeline and grade groups take it", e.kind);
            put(&mut p.seq_mut(sid)?.bus_mut(*b).context("no such bus")?.afx, e)?
        }
        Target::Timeline(_) | Target::Group(_) => {
            ensure!(video, "{} is an effect for sound: tracks (track:A1), buses and the master take it", e.kind);
            ensure!(e.comp == 0, "a composition as an effect is of clips only");
            match t {
                Target::Group(g) => put(&mut p.groups.iter_mut().find(|x| x.id == *g).context("no such group")?.fx, e)?,
                _ => put(&mut p.seq_mut(sid)?.fx, e)?,
            }
        }
        _ => bail!("effects can be added to clips, tracks, buses, the master, the timeline and grade groups"),
    }
    Ok(())
}
/// A target that only has sound: effects of both kinds are meant for it.
fn hears(p: &Project, sid: Id, t: &Target) -> bool {
    match t {
        Target::Master | Target::Bus(_) => true,
        Target::Track(t) => p.seq(sid).and_then(|s| s.track(*t)).is_none_or(|t| t.kind != TrackKind::Video),
        Target::Clip(c) => p.seq(sid).and_then(|s| s.find(*c)).is_some_and(|f| f.0.kind == TrackKind::Audio),
        _ => false,
    }
}
fn is_audio_fx(p: &Project, sid: Id, id: Id) -> bool {
    let Some(s) = p.seq(sid) else { return false };
    s.mix_fx().chain(s.tracks().flat_map(|t| t.afx.iter().chain(t.clips.iter().flat_map(|c| c.afx.iter())))).any(|e| e.id == id)
}
/// Finds an effect anywhere in a timeline: the list it is in and its place there.
pub(super) fn with_fx(p: &mut Project, sid: Id, id: Id, f: impl FnOnce(&mut Vec<Effect>, usize)) -> Result<()> {
    let at = |l: &[Effect]| l.iter().position(|e| e.id == id);
    for g in &mut p.groups {
        if let Some(i) = at(&g.fx) {
            f(&mut g.fx, i);
            return Ok(());
        }
    }
    let s = p.seq_mut(sid)?;
    if let Some(i) = at(&s.fx) {
        f(&mut s.fx, i);
        return Ok(());
    }
    if let Some(t) = s.video.iter().find(|t| at(&t.fx).is_some()).map(|t| t.id) {
        let t = p.track_mut(sid, t)?;
        let i = at(&t.fx).context("fx")?;
        f(&mut t.fx, i);
        return Ok(());
    }
    if let Some(l) = s.mix_fx_mut(id) {
        let i = at(l).context("fx")?;
        f(l, i);
        return Ok(());
    }
    let hit = s.tracks().find_map(|t| {
        if at(&t.afx).is_some() {
            return Some((t.id, 0));
        }
        t.clips.iter().find(|c| c.fx.iter().chain(&c.afx).any(|e| e.id == id)).map(|c| (t.id, c.id))
    });
    let (t, c) = hit.ok_or_else(|| crate::there::no_fx(s, id))?;
    let tr = s.track_mut(t).context("track")?;
    if c == 0 {
        let i = at(&tr.afx).context("fx")?;
        f(&mut tr.afx, i);
        return Ok(());
    }
    let i = tr.index_of(c).context("clip")?;
    let c = std::sync::Arc::make_mut(&mut tr.clips[i]);
    let l = if at(&c.fx).is_some() { &mut c.fx } else { &mut c.afx };
    let i = at(l).context("fx")?;
    f(l, i);
    Ok(())
}
fn title(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        // graphics of OGraf templates (title-html)
        "add" if super::ograf::wanted(a) => return super::ograf::add(app, a),
        "add" if a.get("actions").is_some() => bail!("give template (the path of a graphic's manifest) with actions: a plain title has none. Nothing was done"),
        "set" if a.get("fields").is_some() || a.get("actions").is_some() => return super::ograf::set(app, a),
        "get" if let Some(r) = super::ograf::get(app, a) => return r,
        op if super::title_data::OPS.contains(&op) => return super::title_data::run(app, c, a),
        op if super::title_slots::OPS.contains(&op) => return super::title_slots::run(app, a),
        "font_set" => return super::spelling::font_set(app, a),
        "words" => return super::spelling::words(app, a),
        "introduce" => return super::introduce::run(app, c, a),
        "behind" => return super::vision::front::behind(app, c, a),
        "template_save" => return super::title_templates::template_save(app, a),
        "template_apply" => return super::title_templates::template_apply(app, a),
        "template_list" => return super::title_templates::template_list(app),
        "template_import" => return super::title_templates::template_import(a),
        "template_update" => return super::title_templates::template_update(app, a),
        "presets" => return super::titles::presets(a),
        "fonts" => return super::titles::fonts(a),
        op if super::titles::OPS.contains(&op) => return super::titles::run(app, a),
        _ => {}
    }
    let seq = app.seq(a)?;
    let vals = a.get("values").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    super::titles::check_words(&vals)?;
    let runs = a.get("runs").map(super::titles::runs).transpose()?;
    let own = super::library::own_of("title", a.str("preset").unwrap_or(""))?;
    let preset = own.as_ref().map(|o| o.base.as_str()).or(a.str("preset"));
    let look = match preset.filter(|_| a.op() == "set") {
        Some(id) => {
            edit_spec(ClipKind::Title, id, Time::SECOND)?;
            Some(pn_render::titles::preset_for(id, seq.width, seq.height).with_context(|| format!("the preset '{id}' is damaged"))?)
        }
        None => None,
    };
    let apply = |c: &mut Clip| -> Result<()> {
        if let Some(look) = &look {
            // the whole look is that of the preset: nothing of the one before is left; the words stay
            let text = c.gen_params.text("text").to_string();
            c.gen_params = look.clone();
            c.gen_params.set_text("text", &text);
        }
        if let Some(ty) = a.str("type") {
            value::set(&mut c.gen_params, schemas::title(), "d3", &json!(ty == "text3d"), None, None)?
        }
        for (k, v) in own.iter().flat_map(|o| &o.values).filter(|x| x.0 != "text" || look.is_none()) {
            value::set(&mut c.gen_params, schemas::title(), k, v, None, None)?
        }
        if let Some(t) = a.str("text").or(vals.get("text").and_then(Value::as_str)) {
            super::titles::set_text(c, t)
        }
        // (of a subtitle: the style of its track lies under it)
        let under = under(&seq, &Target::Title(c.id));
        for (k, v) in vals.iter().filter(|x| x.0 != "text" || !x.1.is_string()) {
            value::set(&mut c.gen_params, schemas::title(), k, v, None, None)?;
            if let Some(u) = under.as_ref().filter(|_| !v.is_null()) {
                value::over(&mut c.gen_params, schemas::title(), k, u)
            }
        }
        if let Some(r) = &runs {
            c.runs = r.clone()
        }
        Ok(())
    };
    let at = a.time("at", app, &seq)?;
    let dur = a.dur("dur", seq.rate)?.unwrap_or(Time::SECOND * 5);
    let track = a.track("track", &seq)?;
    let list = if a.op() == "set" { a.need_clips("clips", app, &seq)? } else { vec![] };
    let (r, info) = app.mutate(a, "Title", |p| {
        if a.op() == "set" {
            for c in &list {
                let c = p.clip_mut(seq.id, *c)?;
                ensure!(c.kind == ClipKind::Title, "clip:{} is not a title", c.id);
                apply(c)?
            }
            if let Some(s) = p.seq(seq.id) {
                super::titles::warn(s, &list)
            }
            return Ok(Value::Null);
        }
        let s = edit_spec(ClipKind::Title, preset.unwrap_or("basic"), dur)?;
        let mode = if track.is_some() { ed::PlaceMode::Overwrite } else { ed::PlaceMode::PlaceOnTop };
        let r = ed::place(p, seq.id, &s, mode, at.unwrap_or(app.playhead(&seq)), track, None, None)?;
        for i in &r.video {
            apply(p.clip_mut(seq.id, *i)?)?
        }
        if let Some(s) = p.seq(seq.id) {
            super::titles::warn(s, &r.video)
        }
        Ok(json!({"clip": r.video.first().map(|i| cid(*i)), "start": time_json(&seq, r.start), "end": time_json(&seq, r.end)}))
    })?;
    Ok(with(info, r).into())
}
fn edit_spec(kind: ClipKind, gen_: &str, dur: Time) -> Result<ed::SourceSpec> {
    if kind == ClipKind::Title {
        ensure!(
            schemas::TITLE_PRESETS.iter().any(|t| t.id == gen_),
            "unknown title preset '{gen_}'. Available: {}",
            schemas::TITLE_PRESETS.iter().map(|g| g.id).collect::<Vec<_>>().join(", ")
        )
    }
    Ok(ed::SourceSpec { kind, generator: gen_.into(), src_in: Some(Time::ZERO), src_out: Some(dur), ..Default::default() })
}
/// The plain operations; the others are in `subtitles`.
pub(super) fn subtitle(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let track = a.track("track", &seq)?;
    let subs = || seq.subs.iter().filter(|t| track.is_none_or(|x| x == t.id)).flat_map(|t| t.clips.iter());
    match a.op() {
        "list" => return Ok(json!({"subtitles": subs().map(|c| json!({"clip": cid(c.id), "start": c.start.secs(), "end": c.end().secs(), "text": c.gen_params.text("text")})).collect::<Vec<_>>()}).into()),
        "export_srt" => {
            // several languages never go into one file
            let one = subtitle_track(&seq, track)?;
            let on = || seq.subs.iter().filter(|t| one == Some(t.id));
            // what is not shown is not written
            let subs = || on().flat_map(|t| t.clips.iter()).filter(|c| c.enabled);
            let f = |t: Time| { let ms = t.to_scale(1000); format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000) };
            let s: String = subs().enumerate().map(|(i, c)| format!("{}\n{} --> {}\n{}\n\n", i + 1, f(c.start), f(c.end()), c.gen_params.text("text"))).collect();
            let path = crate::files::target(a, &["srt"])?;
            crate::nested::captions_told(&app.project(), &seq, subs().count(), "op=export_srt")?;
            crate::files::put(app, a, &path, s.as_bytes())?;
            let off = on().flat_map(|t| t.clips.iter()).filter(|c| !c.enabled).count();
            if off > 0 {
                value::warn(format!("{off} disabled subtitle{} not written", if off == 1 { " is" } else { "s are" }))
            }
            let moved = subs().filter(|c| pn_interchange::subtitle::moved(c)).count();
            if moved > 0 {
                value::warn(format!("{moved} caption{} a place, size, opacity or blend of {} own, which the file does not say", if moved == 1 { " has" } else { "s have" }, if moved == 1 { "its" } else { "their" }))
            }
            if let Some(t) = on().find(|t| t.muted) {
                value::warn(format!("{} is hidden in the timeline; its subtitles are written", seq.track_label(t.id)))
            }
            let mut o = json!({"path": path, "count": subs().count(), "track": one.map(|t| seq.track_label(t))});
            // what is left out of it: all but the text and its times
            if let Some(t) = one.and_then(|t| seq.track(t)) {
                use pn_interchange::{ExportOptions, Format, subtitle};
                let (_, left) = subtitle::write(&subtitle::from_track(&seq, t), Format::Srt, &ExportOptions { plain_text: true, ..Default::default() })?;
                if !left.is_empty() {
                    o["warnings"] = json!(left.iter().map(|w| w.to_string()).collect::<Vec<_>>())
                }
            }
            return Ok(o.into());
        }
        "clear" if pn_model::actor() != "person" => {
            let with: Vec<String> = seq.subs.iter().filter(|t| !t.clips.is_empty()).map(|t| format!("{} ({} subtitles)", seq.track_label(t.id), t.clips.len())).collect();
            match track {
                Some(t) => {
                    subtitle_track(&seq, Some(t))?;
                }
                None => {
                    ensure!(!with.is_empty(), "'{}' has no subtitles", seq.name);
                    ensure!(with.len() < 2, "there are several subtitle tracks: give track, the one that is cleared. {}", with.join(", "))
                }
            }
        }
        _ => {}
    }
    let mut items: Vec<(Time, Time, String)> = vec![];
    match a.op() {
        "add" => items.push((a.need_time("at", app, &seq)?, a.dur("dur", seq.rate)?.unwrap_or(Time::SECOND * 2), a.need("text")?.into())),
        "add_many" => {
            for (n, v) in a.list("items").iter().enumerate() {
                let time = json!({"type": ["number", "string"]});
                let v = Args::new(crate::check::members(&format!("items[{n}]"), json!({"text": {"type": "string"}, "start": time, "end": time}), v)?)?;
                let t = |k: &str| v.time(k, app, &seq).and_then(|t| t.context("is needed")).with_context(|| format!("items[{n}]: {k}"));
                let (s, e) = (t("start")?, t("end")?);
                ensure!(e > s && s >= Time::ZERO, "items[{n}]: end ({}) must be after start ({})", tc(&seq, e), tc(&seq, s));
                items.push((s, e - s, v.str("text").with_context(|| format!("items[{n}] needs text"))?.into()))
            }
        }
        "import_srt" => {
            let off = a.f64("offset").unwrap_or(0.0);
            let text = pn_base::bounded::text(&abs_path(a.need("path")?), pn_base::bounded::DOCUMENT)?;
            let mut early = 0;
            let (cues, left) = parse_srt(&text)?;
            if !left.is_empty() {
                let some = left.iter().take(20).cloned().collect::<Vec<_>>().join("; ");
                value::warn(format!("{} of {} cues are not taken: {some}{}", left.len(), left.len() + cues.len(), if left.len() > 20 { "; …" } else { "" }));
            }
            // one that is far behind everything makes the timeline that long
            let end = seq.duration().secs().max(cues.iter().map(|c| c.1 + off).filter(|e| *e <= seq.duration().secs() + 3600.0).fold(0.0, f64::max));
            let far: Vec<String> = cues.iter().filter(|c| c.0 + off > end + 3600.0).map(|c| format!("'{}' at {}", c.2.chars().take(40).collect::<String>(), Time::from_secs(c.0 + off).clock())).collect();
            if !far.is_empty() {
                value::warn(format!("{} more than an hour behind the rest, which makes the timeline that long: {}", if far.len() == 1 { "one cue is" } else { "some cues are" }, far.iter().take(8).cloned().collect::<Vec<_>>().join(", ")));
            }
            for (s, e, t) in cues {
                early += (s + off < 0.0) as usize;
                let s = (s + off).max(0.0);
                items.push((Time::from_secs(s), Time::from_secs((e + off - s).max(0.04)), t))
            }
            if early > 0 {
                value::warn(format!("{early} subtitles would begin before the timeline with offset {off}: they begin at its head"))
            }
        }
        _ => {}
    }
    let (r, info) = app.mutate(a, "Subtitles", |p| match a.op() {
        "set" => {
            for c in a.need_clips("clips", app, &seq)? {
                pn_model::rich::set_text(p.clip_mut(seq.id, c)?, a.need("text")?)
            }
            Ok(Value::Null)
        }
        "clear" => {
            let ids: Vec<Id> = seq.subs.iter().filter(|t| track.is_none_or(|x| x == t.id)).map(|t| t.id).collect();
            for t in ids {
                p.track_mut(seq.id, t)?.clips.clear()
            }
            Ok(Value::Null)
        }
        _ => {
            let mut ids = vec![];
            for (t, d, x) in &items {
                // (the track is made by the first of them)
                let to = track.or_else(|| p.seq(seq.id).and_then(|s| s.subs.first().map(|s| s.id)));
                let over: Vec<String> = p.seq(seq.id).and_then(|s| s.track(to?)).into_iter().flat_map(|k| &k.clips).filter(|c| c.start < *t + *d && c.end() > *t).map(|c| format!("clip:{} [{}..{})", c.id, seq.rate.to_frame_round(c.start), seq.rate.to_frame_round(c.end()))).collect();
                let new = ed::add_subtitle(p, seq.id, track, *t, *d, x)?;
                if !over.is_empty() {
                    let parts: Vec<String> = p.seq(seq.id).and_then(|s| s.find(new)).into_iter().flat_map(|f| f.0.clips.iter()).filter(|c| seq.clip(c.id).is_none() && c.id != new).filter(|c| !ids.contains(&cid(c.id))).map(|c| cid(c.id)).collect();
                    value::warn(format!("the subtitle at frame {} covers part of {}{}", seq.rate.to_frame_round(*t), over.join(", "), if parts.is_empty() { String::new() } else { format!(", whose text goes on behind it as {}", parts.join(", ")) }))
                }
                ids.push(cid(new))
            }
            Ok(json!({"count": ids.len(), "clips": ids.into_iter().take(50).collect::<Vec<_>>()}))
        }
    })?;
    Ok(with(info, r).into())
}
/// The subtitle track that a file is made of: the one that was named, or the only one that has any.
pub(super) fn subtitle_track(seq: &Sequence, named: Option<Id>) -> Result<Option<Id>> {
    if let Some(t) = named {
        ensure!(seq.subs.iter().any(|s| s.id == t), "track {} holds no subtitles. Subtitle tracks: {}", seq.track_label(t), seq.subs.iter().map(|t| seq.track_label(t.id)).collect::<Vec<_>>().join(", "));
        return Ok(Some(t));
    }
    let with: Vec<&std::sync::Arc<Track>> = seq.subs.iter().filter(|t| !t.clips.is_empty()).collect();
    let name = |t: &Track| format!("{} ({}{} subtitles)", seq.track_label(t.id), if t.name.is_empty() { String::new() } else { format!("{}, ", t.name) }, t.clips.len());
    ensure!(with.len() < 2, "there are several subtitle tracks, one file holds one of them: give track. {}", with.iter().map(|t| name(t)).collect::<Vec<_>>().join(", "));
    Ok(with.first().map(|t| t.id))
}
/// Cues of a subtitle file (begin, end, text), and those that are none, with where they stand and why.
pub(crate) fn parse_srt(s: &str) -> Result<(Vec<(f64, f64, String)>, Vec<String>)> {
    let s = s.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let t = |x: &str| -> Option<f64> {
        let x = x.split_whitespace().next()?.replace(',', ".");
        let p: Vec<&str> = x.split(':').collect();
        let n: Vec<f64> = p.iter().filter_map(|v| v.parse().ok()).collect();
        if n.len() != p.len() || n.iter().any(|x| !x.is_finite() || *x < 0.0) {
            return None;
        }
        Some(match n.len() {
            3 => n[0] * 3600.0 + n[1] * 60.0 + n[2],
            2 => n[0] * 60.0 + n[1],
            _ => return None,
        })
    };
    let (mut out, mut left) = (vec![], vec![]);
    let mut line = 1;
    for block in s.split("\n\n") {
        let at = line + block.lines().take_while(|l| l.trim().is_empty()).count();
        line += block.lines().count() + 1;
        let l: Vec<&str> = block.lines().filter(|l| !l.trim().is_empty()).collect();
        let Some(first) = l.first() else { continue };
        let no = |why: &str, text: &str| format!("line {at}: '{}' {why}", text.chars().take(40).collect::<String>());
        let Some(i) = l.iter().position(|x| x.contains("-->")) else {
            left.push(no("has no time (begin --> end)", &l.join(" ")));
            continue;
        };
        let (a, b) = l[i].split_once("-->").unwrap();
        let text = l[i + 1..].join("\n").replace("<i>", "").replace("</i>", "").replace("<b>", "").replace("</b>", "");
        match (t(a), t(b)) {
            (Some(a), Some(b)) if b > a && !text.is_empty() => out.push((a, b, text)),
            (Some(a), Some(b)) if b > a => left.push(no("has no text", first)),
            (Some(a), Some(b)) => left.push(no(if b < a { "ends before it begins" } else { "has no length" }, &text)),
            _ => left.push(no("has a time that cannot be read", l[i])),
        }
    }
    ensure!(!out.is_empty(), "no subtitles found{}", if left.is_empty() { String::new() } else { format!("; not taken: {}", left.join("; ")) });
    Ok((out, left))
}

#[cfg(test)]
mod automatic_tests {
    use crate::{App, Ctx};
    use pn_base::*;
    use pn_engine::Engine;
    use pn_model::*;
    use serde_json::{Value, json};
    use std::sync::Arc;

    /// A clip of N-Log with a light effect on it.
    fn app() -> (Arc<App>, String) {
        let mut p = Project { next_id: 1000, ..Default::default() };
        let mut m = MediaItem { id: 7, name: "A001".into(), path: "/no/A001.mov".into(), ..Default::default() };
        m.info.video.push(VideoStream {
            width: 1920,
            height: 1080,
            rate: FrameRate::new(25, 1),
            frames: 1000,
            duration: Time::SECOND * 40,
            ..Default::default()
        });
        m.info.duration = Time::SECOND * 40;
        m.info.color_space = "nlog".into();
        p.add_media(m);
        let c = Clip { id: 11, media: 7, start: Time::ZERO, dur: Time::SECOND * 4, ..Default::default() };
        let q = Sequence {
            name: "T".into(),
            width: 1920,
            height: 1080,
            rate: FrameRate::new(25, 1),
            video: vec![Arc::new(Track { id: 1, clips: vec![Arc::new(c)], ..Default::default() })],
            ..Default::default()
        };
        p.active_sequence = p.add_sequence(q);
        let a = App::new(Engine::with(Document::new(p)));
        let r = a.call(&Ctx::none(), "fx", json!({"op": "add", "target": "clip:11", "type": "halation"})).unwrap().json;
        let fx = r["fx"].as_array().map_or(r["fx"].clone(), |v| v[0].clone());
        (a, fx.as_str().unwrap().to_string())
    }
    fn call(a: &App, tool: &str, v: Value) -> Value {
        a.call(&Ctx::none(), tool, v).unwrap().json
    }
    #[test]
    fn the_number_in_use() {
        let (a, fx) = app();
        let want = 0.65 * 12.5f64.powf(0.73);
        let get = || call(&a, "param_get", json!({"target": fx, "params": ["threshold"]}))["params"][0].clone();
        let close = |v: &Value| (v.as_f64().unwrap() - want).abs() < 0.01;
        // not set: what is in use, and that nobody set it
        let d = get();
        assert!(close(&d["value"]) && d["automatic"] == json!(true) && d["auto"] == json!(true), "{d}");
        assert!((d["headroom"].as_f64().unwrap() - 12.5).abs() < 0.1, "{d}");
        assert_eq!(d["default"], json!(0.65));
        let all = call(&a, "param_get", json!({"target": fx}));
        assert!(close(&all["automatic"]["threshold"]), "{all}");
        // a value that equals the default is a value
        call(&a, "param_set", json!({"target": fx, "values": {"threshold": 0.65}}));
        let d = get();
        assert!((d["value"].as_f64().unwrap() - 0.65).abs() < 1e-6 && d["automatic"] == Value::Null, "{d}");
        assert!(call(&a, "param_get", json!({"target": fx}))["values"]["threshold"] == json!(0.65));
        // so is what was found; null goes back
        call(&a, "param_set", json!({"target": fx, "values": {"threshold": want}}));
        assert!(get()["automatic"] == Value::Null);
        call(&a, "param_set", json!({"target": fx, "values": {"threshold": null}}));
        assert!(get()["automatic"] == json!(true));
        // a change counts from what is in use
        call(&a, "param_set", json!({"target": fx, "values": {"threshold": {"add": 1.0}}}));
        assert!((get()["value"].as_f64().unwrap() - want - 1.0).abs() < 0.02, "{}", get());
        call(&a, "param_set", json!({"target": fx, "values": {"threshold": null}}));
        // the first keyframe holds it
        call(&a, "keyframe", json!({"op": "add", "target": fx, "param": "threshold", "at": "1"}));
        let k = call(&a, "keyframe", json!({"op": "list", "target": fx, "param": "threshold"}));
        assert!(
            k.to_string().contains(&format!("{:.2}", (want * 100.0).round() / 100.0)) || k.to_string().contains(&format!("{want:.3}")),
            "{k}"
        );
        // Why says where it comes from
        call(&a, "keyframe", json!({"op": "clear", "target": fx, "param": "threshold"}));
        call(&a, "param_set", json!({"target": fx, "values": {"threshold": null}}));
        let w = call(&a, "param_get", json!({"target": fx, "params": ["threshold"], "why": true}))["why"]["threshold"].clone();
        let last = w.as_array().unwrap().last().unwrap();
        assert!(
            last["level"] == json!("automatic") && last["used"] == json!(true) && last["evidence"].as_str().unwrap().contains("12.5"),
            "{w}"
        );
        // the description says what it means that nothing is set
        let s = call(&a, "schema_get", json!({"kind": "effect", "id": "halation"}));
        assert!(s.to_string().contains("automatic"), "{s}");
    }
    #[test]
    fn older_numbers_are_the_number_in_use() {
        let (a, fx) = app();
        call(&a, "param_set", json!({"target": fx, "values": {"scene_light": false}}));
        let d = call(&a, "param_get", json!({"target": fx, "params": ["threshold"]}))["params"][0].clone();
        assert!((d["value"].as_f64().unwrap() - 0.65).abs() < 1e-6 && d["automatic"] == json!(true), "{d}");
    }
}
