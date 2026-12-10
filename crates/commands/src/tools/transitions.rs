//! Transitions: putting them on cuts, changing many at once, what a person uses by default, and the media they need.
use super::*;
use ed::{Room, Short, home_of, put_transition};
use pn_engine::library as lib;
use pn_model::edit as ed;
use pn_model::transition::Missing;
use serde_json::Map;

pub(super) fn tool() -> ToolDef {
    D { name: "transition", title: "Transitions", zh: "转场", core: false, ro: false, destr: true, idem: true,
        ops: &["set", "add", "toggle", "replace", "copy", "remove", "find", "check", "default", "preset_save", "preset_apply", "list", "add_all"],
        desc: "Transitions on cuts. A cut is an edit: \"clip:12.head\" (between the previous clip and clip:12; .tail where nothing follows). Every op takes edits:[...] or clips + edge. \
op=set(edits, type?, dur?, align?, values?, handles?) puts this one there, instead of what was there ; add(clips | edits | track, from?, to?) puts one on every cut between these clips (none of them touch: on the cuts at their edges; a track: all its cuts) that has none yet, says what it skipped (add_all: on every cut, also where there is one) ; toggle(edits, to? cut|dissolve|smooth, type?, dur?) goes cut → dissolve (type, cross_dissolve when nothing is said) → smooth cut → cut, one that is there keeps its length and place ; replace(type, with_type?, edits | clips | track | everywhere) changes the kind of the transitions that are there and keeps length, place, easing and what the new kind also has ; copy(from: transition:12.head, edits) the same type, length, place and parameters on other cuts ; remove(edits) ; find(type?, track?, from?, to?) lists transitions with their length, place and missing media ; check(edits) how much media there is beside each cut and the longest transition without missing media, smooth:true also how much of the picture a smooth cut can follow (the rest dissolves) ; default(type?, dur?, align?, values?, sound?, reset?) the person's preference, which only the interface reads: set and add without a type are ALWAYS a cross dissolve of 1 s centred on the cut (audio_fade on sound tracks), and the reply lists under assumed what was not said ; preset_save(from, name) / preset_apply(preset own:3, edits) keep type, length, place, easing and parameters for all projects ; list(type?, text?) kinds with their parameters. \
set with type=custom takes template: a composition with two inputs or a template of one (comp op=template_save, kind=transition), or a plug-in; its published parameters are values. align: start (at the cut), center, end, or 0..1 = share before the cut. handles says what happens where media is missing: freeze (edge frame stands; that is how it is unless values say otherwise), bounce (frames beside it backwards), repeat (frames beside it again), shorten, fit (moved over the cut, then shortened), trim (clips are ripple trimmed until there is enough), skip (stays a cut). A reply says how many have too little (short), which and what is shown instead (missing_frames), and what mends it (hint). Every kind has ease (auto, linear, smooth, s_curve, ease_in, ease_out, custom with ease_from/ease_to = Bezier handles) and missing (freeze, bounce, repeat) among its values; change single values later with param_set target transition:12.head. Sound tracks use audio_fade (curve linear|equal_power|s_curve|exponential). Files that other applications read lose most of it: timeline_export says what.",
        schema: || obj(json!({
            "edits": strs("Cuts: \"clip:12.head\", \"clip:12.tail\", \"transition:12.head\"."), "clips": clips_s(), "edge": en(&["head", "tail", "both"], "Which edges of clips (default head)."),
            "type": st("Transition id, e.g. cross_dissolve, dip_to_color, morph_cut (smooth cut), wipe, push, audio_fade (op=list). Without it: cross_dissolve, always."), "with_type": st("replace: only transitions of this type."),
            "dur": dur_s("Length (without it 1 s)."), "align": json!({"description": "start | center | end, or 0..1 = share before the cut.", "type": ["string", "number"]}), "values": free("Parameters, {\"ease\": \"smooth\", \"color\": \"#ffffff\"}; duration and align may be among them."),
            "handles": en(&["freeze", "bounce", "repeat", "shorten", "fit", "trim", "skip"], "Where media is missing beside the cut (default freeze)."), "to": en(&["cut", "dissolve", "smooth"], "toggle: not the next one but this."),
            "from": st("copy, preset_save: transition:12.head. add, find: first moment."), "until": st("add, find: last moment."), "preset": st("own:3"), "name": st("Name of the preset."), "overwrite": boolean("preset_save: replace the preset of this name (library op=restore puts the old one back)."), "text": st("list: filter."),
            "track": st("add, replace, find: all cuts of this track."), "everywhere": boolean("replace: on all tracks."), "smooth": boolean("check: look at the pictures too."), "template": st("type=custom: a template of a transition (name in the library, or file), comp:5, plug:<id>@<major>."), "media": free("type=custom: what the loaders of a template show, {\"<node or name>\": \"media:7\"}."), "sound": boolean("default: of sound tracks."), "reset": boolean("default: as delivered."), "timeline": tl_s()})), run }.into()
}
/// An edit: the clip and the side that a transition belongs to.
type Edit = (Id, bool);
fn edit_of(app: &App, seq: &Sequence, s: &str) -> Result<Edit> {
    let x = s.strip_prefix("transition:").or_else(|| s.strip_prefix("clip:")).unwrap_or(s);
    let (c, e) = x.split_once('.').unwrap_or((x, "head"));
    let id = parse_id(c).with_context(|| format!("'{s}' is not an edit; use \"clip:12.head\""))?;
    ensure!(matches!(e, "head" | "tail"), "'{s}' is not an edit; use \"clip:{id}.head\" or \"clip:{id}.tail\"");
    if seq.clip(id).is_none() {
        return Err(no_clip(&app.project(), seq, id));
    }
    Ok((id, e == "head"))
}
fn name(e: Edit) -> String {
    format!("transition:{}.{}", e.0, if e.1 { "head" } else { "tail" })
}
/// The edits a call names. `home`: where the transition of a cut lives, whichever side was named.
fn edits(app: &App, seq: &Sequence, a: &Args, home: bool) -> Result<Vec<Edit>> {
    let mut v: Vec<Edit> = vec![];
    for s in a.strings("edits") {
        v.push(edit_of(app, seq, &s)?)
    }
    if a.get("clips").is_some() || v.is_empty() {
        let e = a.str("edge").unwrap_or("head");
        for c in a.need_clips("clips", app, seq)? {
            if e != "tail" {
                v.push((c, true))
            }
            if e != "head" {
                v.push((c, false))
            }
        }
    }
    if home {
        v = v.into_iter().map(|e| home_of(seq, e.0, e.1)).collect();
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|e| seen.insert(*e));
    Ok(v)
}
fn at(seq: &Sequence, e: Edit) -> Option<&Transition> {
    let c = seq.clip(e.0)?;
    if e.1 { c.head.as_ref() } else { c.tail.as_ref() }
}
fn sound(seq: &Sequence, e: Edit) -> bool {
    seq.find(e.0).is_some_and(|f| f.0.kind == TrackKind::Audio)
}
fn align(v: &Value) -> Result<f32> {
    if let Some(n) = v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())) {
        // the share that lies before the cut
        return super::color::between(n, pn_model::limits::ALIGN, "align", "(a share: 0 starts at the cut, 1 ends at it)");
    }
    Ok(match v.as_str().unwrap_or("") {
        "start" => 0.0,
        "center" | "centre" => 0.5,
        "end" => 1.0,
        _ => bail!("align: start, center, end or a share from 0 to 1, not {v}"),
    })
}
/// `from` and `until` as a part of the timeline.
fn span(app: &App, seq: &Sequence, a: &Args) -> Result<(Time, Time)> {
    let (from, to) = (a.time("from", app, seq)?, a.time("until", app, seq)?);
    if pn_model::actor() != "person" {
        if let Some(t) = from {
            crate::there::inside(seq, t)?;
        }
        if let (Some(x), Some(y)) = (from, to) {
            ensure!(x < y, "until ({}) is not behind from ({})", tc(seq, y), tc(seq, x))
        }
    }
    Ok((from.unwrap_or(Time::ZERO), to.unwrap_or(Time::MAX)))
}
/// What is said about missing media; None: as the transition itself has it.
fn short(a: &Args) -> Result<Option<Short>> {
    let Some(h) = a.str("handles") else { return Ok(None) };
    Ok(Some(match h {
        "freeze" => Short::Show(Missing::Freeze),
        "bounce" => Short::Show(Missing::Bounce),
        "repeat" => Short::Show(Missing::Repeat),
        "shorten" => Short::Shorten,
        "fit" => Short::Fit,
        "trim" => Short::Trim,
        "skip" => Short::Skip,
        o => bail!("handles: freeze, bounce, repeat, shorten, fit, trim or skip, not '{o}'"),
    }))
}
/// The type of `op=set` that is a template, a composition or a plug-in.
const CUSTOM: &str = "custom";
fn custom(kind: &str) -> bool {
    kind == CUSTOM || kind.starts_with("template:")
}
/// What a transition is made from: the call, and where it says nothing what is delivered.
#[derive(Clone, Default)]
struct Wish {
    kind: Option<String>,
    dur: Option<Time>,
    align: Option<f32>,
    values: Map<String, Value>,
}
impl Wish {
    fn of(a: &Args, r: FrameRate) -> Result<Wish> {
        let mut w = Wish { kind: a.str("type").map(str::to_string), dur: a.dur("dur", r)?, align: a.get("align").map(align).transpose()?, ..Wish::default() };
        w.take(a.get("values").and_then(|v| v.as_object()).cloned().unwrap_or_default())?;
        if let Some(d) = w.dur {
            ensure!(d.0 > 0, "a transition needs a positive length");
        }
        Ok(w)
    }
    /// Values with duration and align among them, which count where the call itself does not say them.
    fn take(&mut self, mut v: Map<String, Value>) -> Result<()> {
        if let Some(d) = v.remove("duration") {
            let d = d.as_f64().filter(|d| *d > 0.0).context("duration is a number of seconds")?;
            self.dur = self.dur.or(Some(Time::from_secs(d)));
        }
        if let Some(x) = v.remove("align") {
            self.align = Some(self.align.map_or_else(|| align(&x), Ok)?);
        }
        for (k, x) in v {
            self.values.entry(k).or_insert(x);
        }
        Ok(())
    }
    fn kept(sound: bool) -> Map<String, Value> {
        lib::shelf().transitions.get(if sound { "audio" } else { "video" }).cloned().unwrap_or_default()
    }
    /// The same call makes the same film for everybody: what is not said is what is delivered, never what a person prefers (op=default is read by
    /// interfaces, which then say it).
    /// `alone`: sound is all that the call is about; where pictures are too, what they get is not what sound gets.
    fn make(&self, sound: bool, alone: bool) -> Result<Transition> {
        let delivered = if sound { "audio_fade" } else { "cross_dissolve" };
        // a sound track has one kind, whatever the picture that is linked to it gets
        let kind = if sound { delivered.to_string() } else { self.kind.clone().unwrap_or_else(|| delivered.into()) };
        let s = schemas::transition(&kind).with_context(|| format!("unknown transition '{kind}'. Available: {}", kinds().join(", ")))?;
        let mut t = Transition { dur: self.dur.unwrap_or(Time::SECOND), align: self.align.unwrap_or(0.5), kind, ..Default::default() };
        for (k, x) in &self.values {
            // values for a picture do not fit sound that is linked to it
            if sound && !alone && s.find(k).is_none() && self.kind.as_deref() != Some(delivered) {
                continue;
            }
            value::set(&mut t.params, s, k, x, None, None)?
        }
        Ok(t)
    }
    /// What was asked for, for these edits: a cut of sound has one kind, and nothing else is made of what it has not. (With pictures among the edits the kind is
    /// theirs, and sound that is linked to them is crossfaded.)
    fn fits(&self, seq: &Sequence, list: &[Edit]) -> Result<bool> {
        let alone = !list.is_empty() && list.iter().all(|e| sound(seq, *e));
        let Some(k) = self.kind.as_deref().filter(|k| alone && *k != "audio_fade") else { return Ok(alone) };
        let curves = schemas::transition("audio_fade").and_then(|s| s.def("curve")).map_or(&[][..], |d| d.choices);
        let like = match k {
            "constant_gain" | "equal_gain" | "linear" => " (what is called that elsewhere is the curve linear)",
            "constant_power" | "equal_power" => " (what is called that elsewhere is the curve equal_power)",
            _ => "",
        };
        bail!("'{k}' is not a transition of sound. Sound has audio_fade{like}, with its shape in values {{\"curve\": ...}}: {}", curves.join(", "))
    }
    /// What was not said and is as delivered.
    fn assumed(&self) -> Value {
        let mut o = Map::new();
        if self.kind.is_none() {
            o.insert("type".into(), json!("cross_dissolve (audio_fade on sound tracks)"));
        }
        if self.dur.is_none() {
            o.insert("dur".into(), json!("1 s"));
        }
        if self.align.is_none() {
            o.insert("align".into(), json!("center"));
        }
        Value::Object(o)
    }
    /// The delivered transition with a person's preference over it: only for op=default.
    fn usual(sound: bool) -> Result<Transition> {
        let kept = Wish::kept(sound);
        let delivered = if sound { "audio_fade" } else { "cross_dissolve" };
        let kind = kept.get("type").and_then(|v| v.as_str()).filter(|k| schemas::transition(k).is_some_and(|s| (s.category == "audio") == sound)).unwrap_or(delivered);
        let s = schemas::transition(kind).context("unknown transition")?;
        let mut t = Transition {
            kind: kind.into(),
            dur: kept.get("duration").and_then(|v| v.as_f64()).filter(|d| *d > 0.0).map_or(Time::SECOND, Time::from_secs),
            align: kept.get("align").and_then(|v| v.as_f64()).map_or(0.5, |x| x.clamp(0.0, 1.0) as f32),
            ..Default::default()
        };
        for (k, x) in kept.get("values").and_then(|v| v.as_object()).into_iter().flatten().filter(|(k, _)| s.find(k).is_some()) {
            value::set(&mut t.params, s, k, x, None, None)?
        }
        Ok(t)
    }
}
fn kinds() -> Vec<&'static str> {
    schemas::all_transitions().map(|s| s.id).collect()
}
/// What was put where, in words for the caller.
#[derive(Default)]
struct Told {
    /// What the call did not say.
    assumed: Value,
    made: Vec<Value>,
    skipped: Vec<Value>,
    warn: Vec<String>,
    /// How many have too little media.
    short: usize,
}
impl Told {
    fn put(&mut self, p: &mut Project, sid: Id, e: Edit, t: Transition, how: Option<Short>) -> Result<()> {
        let how = how.unwrap_or(Short::Show(Missing::of(&t)));
        if t.kind == "matte_wipe" {
            let said = t.params.text("media").to_string();
            match pn_model::transition::picture(&t) {
                Some(id) => {
                    let m = p.media.get(&id).with_context(|| format!("media:{id} is not in this project; a picture or clip of the pool drives an image wipe: values {{\"media\": \"media:7\"}}"))?;
                    ensure!(m.info.has_video(), "'{}' (media:{id}) has no picture", m.name);
                }
                None if !said.is_empty() => bail!("'{said}' is not a media item; values {{\"media\": \"media:7\"}}"),
                None => self.warn.push(format!("{}: no picture yet, a plain gradient from left to right stands in for it", name(e))),
            }
        }
        let (t, notes) = put_transition(p, sid, e.0, e.1, t, how)?;
        match t {
            Some(t) => {
                let seq = p.seq(sid).context("no timeline")?;
                let n = seq.rate.to_frame_round(t.dur);
                let mut o = json!({"edit": name(e), "type": t.kind, "frames": n, "align": num_of(t.align)});
                let (before, after) = Room::at(p, seq, e.0, e.1)?.lacks(n, ed::frames_before(n, t.align as f64));
                if before + after > 0 {
                    self.short += 1;
                    o["missing_frames"] = json!({"before_cut": before, "after_cut": after, "shown_instead": ed::missing_word(&t)});
                }
                self.made.push(o);
                self.warn.extend(notes);
            }
            None => self.skipped.push(json!({"edit": name(e), "why": notes.join("; ")})),
        }
        Ok(())
    }
    fn json(mut self) -> Value {
        let mut o = json!({"count": self.made.len()});
        if self.assumed.as_object().is_some_and(|m| !m.is_empty()) {
            o["assumed"] = self.assumed.clone();
        }
        let more = self.made.len().saturating_sub(100);
        self.made.truncate(100);
        o["transitions"] = json!(self.made);
        if more > 0 {
            o["more"] = json!(more);
        }
        if self.short > 0 {
            o["short"] = json!(self.short);
            o["hint"] = json!("short: so many have too little media beside their cut (missing_frames says which and what is shown instead). To mend it: the same call with handles=fit (moved over the cut, then shorter), shorten, trim (the clips are ripple trimmed) or skip");
        }
        if !self.skipped.is_empty() {
            o["skipped"] = json!(self.skipped);
        }
        if !self.warn.is_empty() {
            o["warnings"] = json!(self.warn);
        }
        o
    }
}
fn num_of(x: f32) -> Value {
    pn_model::params::num(x)
}
/// Cuts between the clips; where none of them touch, the cuts at their edges.
fn between(seq: &Sequence, clips: &[Id]) -> Vec<Edit> {
    let (mut inner, mut outer) = (vec![], vec![]);
    for k in seq.tracks().filter(|k| k.kind != TrackKind::Subtitle) {
        for i in 1..k.clips.len() {
            let Some(l) = k.adjacent_prev(i) else { continue };
            match (clips.contains(&l.id), clips.contains(&k.clips[i].id)) {
                (true, true) => inner.push((k.clips[i].id, true)),
                (true, false) | (false, true) => outer.push((k.clips[i].id, true)),
                _ => {}
            }
        }
    }
    if inner.is_empty() { outer } else { inner }
}
/// All cuts between touching clips of tracks, in a range of time.
fn cuts(app: &App, seq: &Sequence, a: &Args, tracks: &[Id]) -> Result<Vec<Edit>> {
    let (from, to) = span(app, seq, a)?;
    let mut v = vec![];
    for k in seq.tracks().filter(|k| k.kind != TrackKind::Subtitle && (tracks.is_empty() || tracks.contains(&k.id))) {
        v.extend((1..k.clips.len()).filter(|i| k.adjacent_prev(*i).is_some() && (from..=to).contains(&k.clips[*i].start)).map(|i| (k.clips[i].id, true)));
    }
    Ok(v)
}
/// Edits that have a transition which plays, on these tracks.
fn existing(app: &App, seq: &Sequence, a: &Args, tracks: &[Id]) -> Result<Vec<Edit>> {
    let (from, to) = span(app, seq, a)?;
    let mut v = vec![];
    for k in seq.tracks().filter(|k| tracks.is_empty() || tracks.contains(&k.id)) {
        for (i, c) in k.clips.iter().enumerate() {
            if c.head.is_some() && (from..=to).contains(&c.start) {
                v.push((c.id, true))
            }
            if c.tail.is_some() && k.adjacent_next(i).is_none() && (from..=to).contains(&c.end()) {
                v.push((c.id, false))
            }
        }
    }
    Ok(v)
}
fn room_json(p: &Project, seq: &Sequence, e: Edit) -> Result<(Room, Value)> {
    let r = Room::at(p, seq, e.0, e.1)?;
    let n = |x: Option<i64>| x.map_or(json!("endless"), |x| json!(x));
    Ok((r, json!({"outgoing_after_cut": n(r.after), "incoming_before_cut": n(r.before)})))
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    if a.op() == "list" {
        let (k, text) = (a.str("type"), a.str("text").unwrap_or("").to_lowercase());
        let hit = |s: &&ParamSchema| k.is_none_or(|k| s.id == k) && (text.is_empty() || [s.id, s.en, s.zh, s.category].iter().any(|x| x.to_lowercase().contains(&text)));
        let one = |s: &'static ParamSchema| {
            json!({"type": s.id, "name": s.en, "name_zh": s.zh, "category": s.category, "params": s.defs.iter().map(|d| super::params::describe(s, d)).collect::<Vec<_>>()})
        };
        let v: Vec<Value> = schemas::all_transitions().filter(hit).map(one).collect();
        ensure!(!v.is_empty(), "no transition like that. Available: {}", kinds().join(", "));
        return Ok(json!({"transitions": v}).into());
    }
    let seq = app.seq(a);
    if a.op() == "default" {
        return default(a, seq.as_ref().map_or(FrameRate::new(25, 1), |s| s.rate));
    }
    let seq = seq?;
    if a.op() != "find" {
        super::openfx::prepare(a.str("type").unwrap_or(""), pn_model::plug::Kind::Transition)?
    }
    let (sid, rate) = (seq.id, seq.rate);
    let track = a.track("track", &seq)?;
    let tracks: Vec<Id> = track.into_iter().collect();
    match a.op() {
        "find" => {
            let k = a.str("type");
            if let Some(k) = k.filter(|k| schemas::transition(k).is_none()) {
                bail!("there is no transition '{k}'. Similar: {}", nearest(k, kinds().iter().copied()).join(", "))
            }
            let mut v = vec![];
            let p = app.project();
            for e in existing(app, &seq, a, &tracks)? {
                let Some(t) = at(&seq, e).filter(|t| k.is_none_or(|k| t.kind == k)) else { continue };
                let n = rate.to_frame_round(t.dur);
                let lacks = Room::at(&p, &seq, e.0, e.1)?.lacks(n, ed::frames_before(n, t.align as f64));
                let mut o = json!({"edit": name(e), "type": t.kind, "frames": n, "align": num_of(t.align)});
                if let Some((k, i, c)) = seq.find(e.0) {
                    o["track"] = json!(seq.track_label(k.id));
                    o["at"] = time_json(&seq, if e.1 { c.start } else { c.end() });
                    if e.1 && k.adjacent_prev(i).is_none() {
                        o["from"] = json!("nothing")
                    }
                }
                if t.off {
                    o["enabled"] = json!(false)
                }
                if lacks != (0, 0) {
                    o["missing_frames"] = json!({"before_cut": lacks.0, "after_cut": lacks.1, "shown_instead": ed::missing_word(t)})
                }
                v.push(o)
            }
            return Ok(json!({"count": v.len(), "transitions": v}).into());
        }
        "check" => {
            let p = app.project();
            let mut v = vec![];
            for e in edits(app, &seq, a, true)? {
                let (r, mut o) = room_json(&p, &seq, e)?;
                let long = |x: f64| r.longest(100_000, x);
                o["edit"] = json!(name(e));
                o["longest"] = match (r.before, r.after) {
                    (None, None) => json!("no limit by media"),
                    _ => json!({"start": long(0.0), "center": long(0.5), "end": long(1.0), "anywhere": r.best(100_000, 0.5).0}),
                };
                if let Some(t) = at(&seq, e) {
                    o["has"] = json!({"type": t.kind, "frames": rate.to_frame_round(t.dur), "align": num_of(t.align)})
                }
                if a.bool("smooth") == Some(true) && !sound(&seq, e) {
                    o["smooth_cut"] = followed(app, &seq, e)?
                }
                v.push(o)
            }
            return Ok(json!({"unit": "timeline frames", "edits": v}).into());
        }
        "preset_save" => {
            let from = a.need("from")?;
            let e = edit_of(app, &seq, from)?;
            let t = at(&seq, e).with_context(|| format!("there is no transition at {from}"))?;
            ensure!(t.comp == 0, "a composition is kept with comp op=template_save, not as a preset of a transition");
            let named = a.str("name").map(str::to_string).or(schemas::transition(&t.kind).map(|s| s.en.to_string())).unwrap_or_default();
            let taken: Vec<String> = lib::shelf().own.iter().filter(|o| o.kind == "transition" && o.name == named.trim()).map(|o| o.key()).collect();
            if !taken.is_empty() {
                ensure!(a.bool("overwrite") == Some(true), "there is a transition preset named '{}' ({}); pass overwrite=true to replace it, or choose another name", named.trim(), taken.join(", "));
                // the old one can be put back: library(op=restore)
                app.call(&Ctx::none(), "library", json!({"op": "remove", "keys": taken}))?;
            }
            let mut o = match app.call(&Ctx::none(), "library", json!({"op": "save", "from": format!("clip:{}", e.0), "edge": if e.1 { "head" } else { "tail" }, "name": named, "timeline": format!("timeline:{sid}")})) {
                Ok(o) => o,
                Err(x) => {
                    if !taken.is_empty() {
                        app.call(&Ctx::none(), "library", json!({"op": "restore", "keys": taken}))?;
                    }
                    return Err(x);
                }
            };
            if !taken.is_empty() {
                o.json["replaced"] = json!(taken);
            }
            return Ok(o.json.into());
        }
        _ => {}
    }
    let how = short(a)?;
    let mut told = Told::default();
    let (o, info) = match a.op() {
        "set" | "add" if a.str("type").is_some_and(custom) => {
            let list = edits(app, &seq, a, true)?;
            let wish = Wish { kind: None, ..Wish::of(a, rate)? };
            if let Some(e) = list.iter().find(|e| sound(&seq, **e)) {
                bail!("{} is of sound: sound has audio_fade", name(*e))
            }
            let of_library = a.str("type").and_then(|t| t.strip_prefix("template:"));
            let named = match of_library {
                Some(n) => n.to_string(),
                None => a.str("template").context("type=custom takes template: a template of a transition (a name of the library, or a file), comp:5, or plug:<id>@<major>")?.to_string(),
            };
            let given = a.get("media").and_then(Value::as_object).cloned().unwrap_or_default();
            let made = a.str("type") == Some(CUSTOM) && named.starts_with(pn_model::plug::PLUG);
            let comp = match named.strip_prefix("comp:") {
                Some(_) => Some(super::comp::comp_id(app, &Args::new(json!({"comp": named}))?)?),
                None => None,
            };
            if let Some(g) = comp.and_then(|c| app.project().comp(c).cloned()) {
                ensure!(g.role == pn_model::comp::CompRole::Transition || g.nodes.iter().any(|n| n.kind == "input" && n.stream == 1), "comp:{} is no transition: it has no second input (comp op=add, kind=input; comp op=set, values={{\"stream\": 1}})", g.id);
                ensure!(given.is_empty(), "media fills the loaders of a template, not those of a composition of the project")
            }
            let template = if made || comp.is_some() { None } else { Some(super::title_templates::of_use(&named, of_library.is_none(), super::title_templates::Use::Transition)?) };
            app.mutate(a, "Transition", |p| {
                let mut t = match (&template, comp) {
                    _ if made => {
                        let key = super::plug::found(&named)?;
                        Transition { kind: key, ..Default::default() }
                    }
                    (Some(t), _) => Transition { kind: pn_model::transition::COMP.into(), comp: super::title_templates::comp_of(p, t, &given)?, ..Default::default() },
                    (None, c) => Transition { kind: pn_model::transition::COMP.into(), comp: c.unwrap_or(0), ..Default::default() },
                };
                let s = pn_model::transition::schema(p, &t).with_context(|| format!("'{}' is no transition", t.kind))?;
                // as long as it was made, where nothing is said
                let own = p.comp(t.comp).map_or(Time::SECOND, |g| if g.duration.0 > 0 { g.duration } else { Time::SECOND });
                (t.dur, t.align) = (wish.dur.unwrap_or(own), wish.align.unwrap_or(0.5));
                for (k, x) in &wish.values {
                    value::set(&mut t.params, s, k, x, None, None)?
                }
                // a composition that shows this timeline cannot be in it
                if t.comp != 0 {
                    ed::mutate_comp(p, t.comp, |_, _| Ok(()))?
                }
                for e in &list {
                    told.put(p, sid, *e, t.clone(), how)?
                }
                Ok(std::mem::take(&mut told))
            })?
        }
        "add" | "add_all" => {
            let list = match (a.get("edits").is_some(), a.get("clips").is_some()) {
                (true, _) => edits(app, &seq, a, true)?,
                (_, true) => {
                    let v = between(&seq, &a.need_clips("clips", app, &seq)?);
                    ensure!(!v.is_empty(), "these clips touch no other clip: there is no cut. edits:[\"clip:12.head\"] puts a transition at a free end");
                    v
                }
                _ => {
                    // the bottom picture track where nothing is said
                    let t = if tracks.is_empty() { vec![seq.video.first().context("no video track")?.id] } else { tracks };
                    cuts(app, &seq, a, &t)?
                }
            };
            let wish = Wish::of(a, rate)?;
            let alone = wish.fits(&seq, &list)?;
            told.assumed = wish.assumed();
            let face = faces(app, &seq, a, &list, wish.kind.as_deref() == Some("morph_cut"));
            // add_all has always put its transition on every cut
            let keep = a.op() == "add";
            app.mutate(a, "Transition", |p| {
                for e in &list {
                    let has = p.seq(sid).and_then(|s| at(s, *e).map(|t| t.kind.clone()));
                    match has.filter(|_| keep) {
                        Some(k) => told.skipped.push(json!({"edit": name(*e), "why": format!("has {k}")})),
                        None => told.put(p, sid, *e, facing(&face, *e, wish.make(sound(&seq, *e), alone)?), how)?,
                    }
                }
                Ok(std::mem::take(&mut told))
            })?
        }
        "set" => {
            // (of a cut there is one, whichever of its clips was named)
            let list = edits(app, &seq, a, true)?;
            let wish = Wish::of(a, rate)?;
            let alone = wish.fits(&seq, &list)?;
            told.assumed = wish.assumed();
            let face = faces(app, &seq, a, &list, wish.kind.as_deref() == Some("morph_cut"));
            app.mutate(a, "Transition", |p| {
                for e in &list {
                    told.put(p, sid, *e, facing(&face, *e, wish.make(sound(&seq, *e), alone)?), how)?
                }
                Ok(std::mem::take(&mut told))
            })?
        }
        "preset_apply" => {
            let key = a.need("preset")?;
            let o = lib::shelf().own(key).cloned().with_context(|| format!("there is no preset {key}"))?;
            ensure!(o.kind == "transition", "{key} is a preset of a {}", o.kind);
            super::library::used(&o);
            let list = edits(app, &seq, a, true)?;
            let mut wish = Wish::of(a, rate)?;
            wish.kind = Some(o.base.clone());
            wish.take(o.values.clone())?;
            let alone = wish.fits(&seq, &list)?;
            app.mutate(a, "Transition", |p| {
                for e in &list {
                    told.put(p, sid, *e, wish.make(sound(&seq, *e), alone)?, how)?
                }
                Ok(std::mem::take(&mut told))
            })?
        }
        "toggle" => {
            let list = edits(app, &seq, a, true)?;
            let wish = Wish::of(a, rate)?;
            let alone = wish.fits(&seq, &list)?;
            // all go to what comes after the first one
            let next = |e: &Edit| match a.str("to") {
                Some(t) => t.to_string(),
                None => match at(&seq, *e).filter(|t| !t.off).map(|t| t.kind.as_str()) {
                    None => "dissolve",
                    Some("morph_cut") => "cut",
                    Some(_) if sound(&seq, *e) => "cut",
                    Some(_) => "smooth",
                }
                .into(),
            };
            let first = list.iter().find(|e| !sound(&seq, **e)).or(list.first()).map(next).context("no edit")?;
            ensure!(matches!(first.as_str(), "cut" | "dissolve" | "smooth"), "to: cut, dissolve or smooth, not '{first}'");
            if first == "dissolve" {
                told.assumed = wish.assumed();
            }
            let face = faces(app, &seq, a, &list, first == "smooth");
            let (r, info) = app.mutate(a, "Transition", |p| {
                for e in &list {
                    let old = p.seq(sid).and_then(|s| at(s, *e).cloned());
                    if first == "cut" {
                        ed::set_transition(p, sid, e.0, e.1, None)?;
                        continue;
                    }
                    let mut t = wish.make(sound(&seq, *e), alone)?;
                    if first == "smooth" && !sound(&seq, *e) {
                        t = Transition { kind: "morph_cut".into(), params: Default::default(), ..t };
                    }
                    // length and place stay while only the kind changes; what the call says is for cuts that have none
                    if let Some(o) = old {
                        (t.dur, t.align) = (o.dur, o.align);
                    }
                    told.put(p, sid, *e, facing(&face, *e, t), how)?
                }
                Ok(std::mem::take(&mut told))
            })?;
            let mut o = r.json();
            o["now"] = json!(first);
            if first == "cut" {
                o["count"] = json!(list.len())
            }
            return Ok(with(info, o).into());
        }
        "replace" => {
            let list = match (a.get("edits").is_some() || a.get("clips").is_some(), a.bool("everywhere") == Some(true)) {
                (true, _) => edits(app, &seq, a, true)?,
                (_, all) => {
                    ensure!(all || !tracks.is_empty(), "replace where? edits, clips, track or everywhere:true");
                    existing(app, &seq, a, &tracks)?
                }
            };
            let only = a.str("with_type");
            let kind = a.need("type")?;
            let s = schemas::transition(kind).with_context(|| format!("unknown transition '{kind}'. Available: {}", kinds().join(", ")))?;
            let wish = Wish::of(a, rate)?;
            let list: Vec<(Edit, Transition)> = list
                .into_iter()
                .filter_map(|e| at(&seq, e).filter(|t| only.is_none_or(|k| t.kind == k)).map(|t| (e, t.clone())))
                .filter(|(e, _)| sound(&seq, *e) == (s.category == "audio"))
                .collect();
            ensure!(!list.is_empty(), "no transition there{}", only.map_or(String::new(), |k| format!(" of type {k}")));
            let face = faces(app, &seq, a, &list.iter().map(|x| x.0).collect::<Vec<_>>(), kind == "morph_cut");
            app.mutate(a, "Transition", |p| {
                for (e, old) in &list {
                    let mut t = Transition { kind: kind.into(), dur: wish.dur.unwrap_or(old.dur), align: wish.align.unwrap_or(old.align), off: old.off, ..Default::default() };
                    // what both kinds have stays, easing above all
                    let from = schemas::transition(&old.kind);
                    for (k, x) in from.and_then(|f| old.params.to_view(f, None).as_object().cloned()).unwrap_or_default() {
                        if s.find(&k).is_some() {
                            let _ = value::set(&mut t.params, s, &k, &x, None, None);
                        }
                    }
                    for (k, x) in &wish.values {
                        value::set(&mut t.params, s, k, x, None, None)?
                    }
                    told.put(p, sid, *e, facing(&face, *e, t), how)?
                }
                Ok(std::mem::take(&mut told))
            })?
        }
        "copy" => {
            let from = a.need("from")?;
            let e0 = edit_of(app, &seq, from)?;
            let t0 = at(&seq, e0).cloned().with_context(|| format!("there is no transition at {from}"))?;
            let list: Vec<Edit> = edits(app, &seq, a, true)?.into_iter().filter(|e| *e != e0).collect();
            ensure!(!list.is_empty(), "copy it where? edits or clips that are not {from} itself");
            let other = list.iter().find(|e| sound(&seq, **e) != sound(&seq, e0));
            let (one, two) = if sound(&seq, e0) { ("sound", "pictures") } else { ("pictures", "sound") };
            ensure!(other.is_none(), "{from} is a transition of {one} and does not fit {}, which is {two}", name(*other.unwrap_or(&e0)));
            app.mutate(a, "Transition", |p| {
                let by = seq.clip(e0.0).map(|c| c.by_ai.clone()).unwrap_or_default();
                for e in &list {
                    pn_model::copies::onto(&by, e.0);
                    told.put(p, sid, *e, t0.clone(), how)?
                }
                Ok(std::mem::take(&mut told))
            })?
        }
        "remove" => {
            let mut list = edits(app, &seq, a, false)?;
            if pn_model::actor() != "person" {
                let (there, none): (Vec<_>, Vec<_>) = list.iter().copied().partition(|e| at(&seq, *e).is_some());
                let edge = |e: &(Id, bool)| format!("the {} of {}", if e.1 { "head" } else { "tail" }, cid(e.0));
                ensure!(!there.is_empty(), "no transition at {}: transition(op=list) lists those there are; nothing was done", none.iter().map(edge).collect::<Vec<_>>().join(", "));
                list = there;
            }
            let mut n = 0;
            let (_, info) = app.mutate(a, "Transition", |p| {
                for e in &list {
                    n += p.seq(sid).is_some_and(|s| at(s, *e).is_some()) as usize;
                    ed::set_transition(p, sid, e.0, e.1, None)?;
                }
                Ok(())
            })?;
            return Ok(with(info, json!({"count": list.len(), "removed": n})).into());
        }
        o => bail!("unknown op '{o}'"),
    };
    Ok(with(info, o.json()).into())
}
/// What a person puts on cuts when nothing else is said; for all projects.
fn default(a: &Args, r: FrameRate) -> Result<Out> {
    let sound = a.bool("sound") == Some(true);
    let key = if sound { "audio" } else { "video" };
    // what it was, so that it can be put back: a preference has no undo step
    let was = Value::Object(Wish::kept(sound));
    if a.bool("reset") == Some(true) {
        super::library::edit(|s| {
            s.transitions.remove(key);
            Ok(())
        })?;
    } else if ["type", "dur", "align", "values"].iter().any(|k| a.get(k).is_some()) {
        let w = Wish::of(a, r)?;
        let mut m = Wish::kept(sound);
        if let Some(k) = &w.kind {
            let s = schemas::transition(k).with_context(|| format!("unknown transition '{k}'. Available: {}", kinds().join(", ")))?;
            ensure!((s.category == "audio") == sound, "'{k}' is not a transition of {}", if sound { "sound" } else { "pictures" });
            if m.get("type").and_then(|v| v.as_str()) != Some(k) {
                // the values were those of another kind
                m.remove("values");
            }
            m.insert("type".into(), json!(k));
        }
        if let Some(d) = w.dur {
            m.insert("duration".into(), json!(d.secs()));
        }
        if let Some(x) = w.align {
            m.insert("align".into(), num_of(x));
        }
        if !w.values.is_empty() {
            let kind = m.get("type").and_then(|v| v.as_str()).unwrap_or(if sound { "audio_fade" } else { "cross_dissolve" });
            let s = schemas::transition(kind).context("unknown transition")?;
            let mut p = ParamSet::default();
            for (k, x) in &w.values {
                value::set(&mut p, s, k, x, None, None)?
            }
            m.insert("values".into(), Value::Object(w.values.clone()));
        }
        super::library::edit(|s| {
            s.transitions.insert(key.into(), m);
            Ok(())
        })?;
    }
    let t = Wish::usual(sound)?;
    let s = schemas::transition(&t.kind).context("unknown transition")?;
    Ok(json!({"note": "read by the interface (⌘T, ⇧⌘T, the Browser), which says it in its calls; set and add never look at it", "was": was, "of": if sound { "sound" } else { "pictures" }, "type": t.kind, "dur": t.dur.secs(), "align": num_of(t.align), "values": t.params.to_view(s, None), "as_delivered": Wish::kept(sound).is_empty()}).into())
}
/// The faces on either side of cuts that become smooth: the motion between the pictures starts from them. Looking at two pictures takes a moment, so it is done
/// for a few cuts of a call that stands, not for a drag, a look or all cuts of a timeline.
fn faces(app: &App, seq: &SequenceRef, a: &Args, list: &[Edit], smooth: bool) -> Vec<(Edit, [[f32; 4]; 2])> {
    let list: Vec<Edit> = list.iter().copied().filter(|e| !sound(seq, *e)).collect();
    if !smooth || list.len() > 4 || a.bool("dry_run") == Some(true) || App::on_a_draft() {
        return vec![];
    }
    let one = |e: Edit| -> Option<[[f32; 4]; 2]> {
        let c = seq.clip(e.0)?;
        let (l, r) = match e.1 {
            true => (seq.find(e.0).and_then(|(k, i, _)| k.adjacent_prev(i).cloned())?, c.clone()),
            false => (c.clone(), seq.find(e.0).and_then(|(k, i, _)| k.adjacent_next(i).cloned())?),
        };
        let h = 540;
        let w = (h * seq.width / seq.height.max(1)).max(64);
        let found = |clip: Id, t: Time| -> Option<Vec<pn_vision::geom::Box2>> {
            let i = super::view::real(super::view::shot(app, seq, t, &pn_render::RenderOpts { only: Some(clip), exact: true, ..pn_render::RenderOpts::new(w, h) }).ok()?).ok()?;
            let rgb: Vec<u8> = i.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
            let p = pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb);
            Some(pn_vision::apple::faces(&p, false, false).ok()?.into_iter().filter(|f| f.confidence >= 0.5).map(|f| f.bounds).collect())
        };
        let (a, b) = (found(l.id, l.end() - seq.rate.frame_dur())?, found(r.id, r.start)?);
        pair(&a, &b)
    };
    list.into_iter().filter_map(|e| Some((e, one(e)?))).collect()
}
/// The largest face of the first picture and the nearest of its kind in the second: middle and half size.
fn pair(a: &[pn_vision::geom::Box2], b: &[pn_vision::geom::Box2]) -> Option<[[f32; 4]; 2]> {
    let size = |x: &pn_vision::geom::Box2| x.w * x.h;
    let of = |x: &pn_vision::geom::Box2| [x.x + x.w * 0.5, x.y + x.h * 0.5, x.w * 0.5, x.h * 0.5];
    let p = a.iter().max_by(|x, y| size(x).total_cmp(&size(y)))?;
    let far = |x: &pn_vision::geom::Box2| {
        let (p, q) = (of(p), of(x));
        (p[0] - q[0]).hypot(p[1] - q[1]) + (p[2] - q[2]).hypot(p[3] - q[3])
    };
    // one that is three times as large is another one, or another shot
    let q = b.iter().filter(|x| (1.0 / 9.0..=9.0).contains(&(size(x) / size(p).max(1e-9)))).min_by(|x, y| far(x).total_cmp(&far(y)))?;
    Some([of(p), of(q)])
}
/// The same transition, with the faces it starts from unless it has some already.
fn facing(found: &[(Edit, [[f32; 4]; 2])], e: Edit, mut t: Transition) -> Transition {
    let Some(f) = found.iter().find(|f| f.0 == e).filter(|_| t.kind == "morph_cut") else { return t };
    if let Some(s) = schemas::transition("morph_cut") {
        if t.params.find("face_a").is_none() && t.params.find("face_b").is_none() {
            let _ = t.params.set(s, "face_a", f.1[0], None).and_then(|_| t.params.set(s, "face_b", f.1[1], None));
        }
    }
    t
}
/// How much of the picture keeps its place or moves along in a smooth cut.
fn followed(app: &App, seq: &SequenceRef, e: Edit) -> Result<Value> {
    let c = seq.clip(e.0).context("clip")?;
    let Some(l) = seq.find(e.0).and_then(|(k, i, _)| k.adjacent_prev(i).cloned()).filter(|_| e.1) else { return Ok(json!("no cut between two clips")) };
    let h = 540;
    let w = (h * seq.width / seq.height.max(1)).max(64);
    let pic = |clip: Id, t: Time| super::view::real(super::view::shot(app, seq, t, &pn_render::RenderOpts { only: Some(clip), exact: true, ..pn_render::RenderOpts::new(w, h) })?);
    // where media are missing there is nothing to follow
    let (a, b) = match (pic(l.id, l.end() - seq.rate.frame_dur()), pic(c.id, c.start)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return Ok(json!(e.to_string())),
    };
    let plan = pn_render::Plan::build(&app.project(), seq, c.start, &pn_render::RenderOpts::new(a.w, a.h));
    let share = pn_render::fx::followed(&plan, &a, &b)?;
    let says = match share {
        x if x >= 0.85 => "the cut is hidden well",
        x if x >= 0.5 => "parts of the picture dissolve",
        _ => "the pictures are too different: it is a dissolve",
    };
    Ok(json!({"follows": (share * 100.0).round() / 100.0, "says": says}))
}
#[cfg(test)]
mod face_tests {
    use super::pair;
    use pn_vision::geom::Box2;
    #[test]
    fn faces_are_paired_by_place_and_size() {
        let b = |x: f32, y: f32, s: f32| Box2::new(x, y, s, s);
        // the largest one of the first picture, the nearest of the second that is about as large
        let a = [b(0.1, 0.1, 0.08), b(0.4, 0.3, 0.2)];
        assert_eq!(pair(&a, &[b(0.8, 0.3, 0.2), b(0.44, 0.31, 0.21), b(0.42, 0.3, 0.04)]), Some([[0.5, 0.4, 0.1, 0.1], [0.545, 0.415, 0.105, 0.105]]));
        assert_eq!((pair(&a, &[]), pair(&[], &a), pair(&a, &[b(0.4, 0.3, 0.02)])), (None, None, None));
    }
}
