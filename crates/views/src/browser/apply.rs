//! What bringing a library item into work means (GT-1): one place for double-click, drops, keys, menus and previews.
use crate::favourites;
use crate::objects::*;
use crate::session::Session;
use crate::viewer::state::Reference;
use pn_base::{Id, Time};
use pn_model::{ClipKind, schemas};
use pn_ui::prelude::{Ui, tr};
use serde_json::{Value, json};

/// Space a LUT file expects when it is a camera LUT: those are camera transforms, not looks.
pub fn camera_lut(s: &Session, path: &str) -> Option<String> {
    if let Some(b) = path.strip_prefix("builtin:") {
        return pn_color::looks::input(b).filter(|i| *i != "rec709").map(str::to_string);
    }
    let lib = s.app.engine.looks.library_seen(&s.f.p)?;
    lib.files.iter().find(|f| *f.path == *path && f.camera()).map(|f| f.input.to_string())
}
/// A LUT on clips: a camera LUT becomes their camera transform, any other LUT their look. What shows no recording (a title, a generator, an adjustment, a
/// compound clip) has neither, and takes it into a node.
pub fn lut(s: &Session, path: &str, clips: &[Id]) -> (&'static str, Value) {
    staged(s, path, clips, camera_lut(s, path).is_some())
}
/// The same as their look, whatever LUT it is.
pub fn look(s: &Session, path: &str, clips: &[Id]) -> (&'static str, Value) {
    staged(s, path, clips, false)
}
fn staged(s: &Session, path: &str, clips: &[Id], camera: bool) -> (&'static str, Value) {
    let mix = pn_engine::library::shelf().mix(path);
    let names = |v: &[Id]| v.iter().map(|c| format!("clip:{c}")).collect::<Vec<_>>();
    // (a look of photos is one of their groups, unless "This photo" is lit)
    if s.seq().is_some_and(|q| q.album) {
        let alone = clips.iter().filter_map(|i| s.clip_ref(*i)).any(|c| s.is_apart(c));
        let mut v = json!({"look": path});
        if mix != 1.0 {
            v["look_amount"] = json!((mix * 100.0).round())
        }
        return ("photo", json!({"op": "edit", "ids": names(clips), "alone": alone, "values": v}));
    }
    let (film, made): (Vec<Id>, Vec<Id>) = clips.iter().copied().partition(|c| s.clip_ref(*c).is_none_or(|c| c.kind == ClipKind::Media));
    let stage = match camera {
        true => json!({"op": "apply", "clips": names(&film), "lut": path, "stage": "camera", "mix": mix}),
        false => json!({"op": "look", "clips": names(&film), "lut": path, "mix": mix}),
    };
    let node = json!({"op": "apply", "clips": names(&made), "lut": path, "mix": mix});
    match (film.is_empty(), made.is_empty()) {
        (_, true) => ("lut", stage),
        (true, false) => ("lut", node),
        (false, false) => ("batch", json!({"ops": [{"tool": "lut", "args": stage}, {"tool": "lut", "args": node}]})),
    }
}
/// The command that puts a library item onto clips or the timeline. Err = why it cannot.
pub fn command(s: &Session, o: &Obj, clips: &[Id]) -> Result<(&'static str, Value), &'static str> {
    let video: Vec<Id> = clips.iter().copied().filter(|c| s.is_video(*c)).collect();
    let addr = |v: &[Id]| v.iter().map(|c| format!("clip:{c}")).collect::<Vec<_>>();
    match o {
        Obj::Lut(p) if video.is_empty() => Err(if p.is_empty() { "" } else { tr("reason.no_clip").text }),
        Obj::Lut(p) => Ok(lut(s, p, &video)),
        Obj::Preset(p) if p.starts_with("own:") => own(s, p, clips),
        Obj::Preset(p) if crate::plugs::blocked(p).is_some() => Err(crate::plugs::blocked(p).unwrap_or_default()),
        Obj::Preset(p) => match p.split_once(':').unwrap_or(("", p)) {
            ("fx", k) if picture_fx(k) && (!video.is_empty() || schemas::audio_fx(k).is_none()) => {
                if video.is_empty() { Err(tr("reason.no_clip").text) } else { Ok(("fx", json!({"op": "add", "clips": addr(&video), "type": k, "domain": "video"}))) }
            }
            ("afx" | "fx", k) if schemas::audio_fx(k).is_some() => {
                let sound: Vec<Id> = sounds(s, clips);
                if sound.is_empty() { Err(tr("reason.no_sound").text) } else { Ok(("fx", json!({"op": "add", "clips": addr(&sound), "type": k, "domain": "audio"}))) }
            }
            ("transition", k) => transition(s, k, None).ok_or(tr("reason.no_cut").text),
            ("title", k) => place(s, json!({"kind": "title", "preset": k, "name": preset_title(p)})),
            ("generator", "adjustment") => place(s, json!({"kind": "adjustment", "name": preset_title(p)})),
            ("generator", k) => place(s, json!({"kind": "generator", "generator": k, "name": preset_title(p)})),
            _ => favourites::apply(s, o, clips),
        },
        o => favourites::apply(s, o, clips),
    }
}
/// What a preset is made from and the values it has: ("fx:gaussian_blur", {radius: 40}). Delivered presets are what they are.
pub fn resolve(key: &str) -> (String, serde_json::Map<String, Value>) {
    match pn_engine::library::shelf().own(key) {
        Some(o) => (o.base_key(), o.values.clone()),
        None => (key.to_string(), Default::default()),
    }
}
/// Of a key that may be one of a preset: the effect itself ("fx:film_grain/mono_400": "film_grain").
pub fn effect_id(key: &str) -> Option<String> {
    resolve(key).0.strip_prefix("fx:").map(str::to_string)
}
/// A preset of one's own does what it is made from, with its values.
fn own(s: &Session, key: &str, clips: &[Id]) -> Result<(&'static str, Value), &'static str> {
    let shelf = pn_engine::library::shelf();
    // effects bring their keyframes, outlines and the rest of their stack: the command knows how
    if let Some(o) = shelf.own(key).filter(|o| matches!(o.kind.as_str(), "fx" | "afx")) {
        let (tool, mut a) = command(s, &Obj::Preset(o.base_key().into()), clips)?;
        a["type"] = json!(key);
        return Ok((tool, a));
    }
    let (base, values) = resolve(key);
    if base == key {
        return Err(tr("reason.gone").text);
    }
    let (tool, mut a) = command(s, &Obj::Preset(base.as_str().into()), clips)?;
    if !values.is_empty() {
        match tool {
            "place" => a["source"]["params"] = Value::Object(values),
            _ => a["values"] = Value::Object(values),
        }
    }
    Ok((tool, a))
}
/// Clips with sound among these, or linked to them.
fn sounds(s: &Session, clips: &[Id]) -> Vec<Id> {
    let Some(q) = s.seq() else { return vec![] };
    let links: Vec<Id> = clips.iter().filter_map(|c| q.clip(*c)).map(|c| c.link).filter(|l| *l != 0).collect();
    q.audio.iter().flat_map(|t| t.clips.iter()).filter(|c| clips.contains(&c.id) || links.contains(&c.link)).map(|c| c.id).collect()
}
fn place(s: &Session, source: Value) -> Result<(&'static str, Value), &'static str> {
    s.seq().ok_or(tr("reason.no_timeline").text)?;
    Ok(("place", json!({"source": source, "mode": "on_top", "at": crate::verbs::cut::place_at(s)})))
}
/// The cut that a transition goes to: the selected one, else the nearest to the playhead.
pub fn cut(s: &Session) -> Option<(Id, Edge)> {
    match s.sel.lead.as_ref().or_else(|| s.sel.iter().last()) {
        Some(Obj::Cut(i, e) | Obj::Transition(i, e)) => Some((*i, *e)),
        // (or that was before the transition was chosen)
        _ => s.chosen_for().find_map(|o| if let Obj::Cut(i, e) | Obj::Transition(i, e) = o { Some((*i, *e)) } else { None }).or_else(|| between_clips(s)).or_else(|| crate::verbs::cut::nearest_cut(s)),
    }
}
/// The nearest place on the target tracks where two pictures meet.
fn between_clips(s: &Session) -> Option<(Id, Edge)> {
    let q = s.seq()?;
    let mut best: Option<(Time, Id)> = None;
    for t in q.video.iter().filter(|t| t.target && !t.locked) {
        // sorted by time: only the neighbourhood of the playhead matters
        let i = t.clips.partition_point(|c| c.end() < s.f.t);
        for k in i.saturating_sub(1)..(i + 3).min(t.clips.len()) {
            if k > 0 && t.clips[k - 1].end() == t.clips[k].start {
                let d = (t.clips[k].start - s.f.t).abs();
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, t.clips[k].id));
                }
            }
        }
    }
    best.map(|b| (b.1, Edge::Head))
}
pub fn transition(s: &Session, kind: &str, at: Option<(Id, Edge)>) -> Option<(&'static str, Value)> {
    let (c, e) = at.or_else(|| cut(s))?;
    let q = s.seq()?;
    let video = s.is_video(c);
    let kind = if video { kind } else { "audio_fade" };
    let old = q.clip(c).and_then(|c| if e == Edge::Head { c.head.as_ref() } else { c.tail.as_ref() });
    let mut a = json!({"op": "set", "clips": [format!("clip:{c}")], "edge": e.id(), "type": kind});
    match old {
        // another kind in the place of one: its length, place and easing stay
        Some(_) if video && !kind.starts_with(TEMPLATE) => a["op"] = json!("replace"),
        Some(t) => a["dur"] = json!(t.dur.secs().to_string()),
        // the kind was chosen; length and place are the preferred ones
        None => {
            let x = preferred(!video);
            (a["dur"], a["align"]) = (x["dur"].clone(), x["align"].clone());
        }
    }
    Some(("transition", a))
}
/// What a person puts on a cut when they ask for a transition and no more: kind, length, place and values, said in full. Commands never look at it
/// themselves, so that a call means the same for everybody.
pub fn preferred(audio: bool) -> Value {
    let delivered = if audio { "audio_fade" } else { "cross_dissolve" };
    let kept = pn_engine::library::shelf().transitions.get(if audio { "audio" } else { "video" }).cloned().unwrap_or_default();
    let kind = kept.get("type").and_then(|v| v.as_str()).filter(|k| schemas::transition(k).is_some_and(|s| (s.category == "audio") == audio)).unwrap_or(delivered);
    let mut a = json!({"type": kind, "dur": kept.get("duration").and_then(|d| d.as_f64()).filter(|d| *d > 0.0).unwrap_or(1.0).to_string(), "align": kept.get("align").and_then(|v| v.as_f64()).unwrap_or(0.5)});
    if let Some(v) = kept.get("values").filter(|v| v.as_object().is_some_and(|m| !m.is_empty())) {
        a["values"] = v.clone();
    }
    a
}
/// The same, as arguments of a call on edits.
pub fn preferred_on(op: &str, edits: Value, audio: bool) -> Value {
    let mut a = preferred(audio);
    (a["op"], a["edits"]) = (json!(op), edits);
    a
}
/// How long it is, or would be.
pub fn transition_length(s: &Session, at: (Id, Edge)) -> Time {
    let c = s.seq().and_then(|q| q.clip(at.0));
    let old = c.and_then(|c| if at.1 == Edge::Head { c.head.as_ref() } else { c.tail.as_ref() });
    old.map_or_else(|| Time::from_secs(preferred(false)["dur"].as_str().and_then(|d| d.parse().ok()).unwrap_or(1.0)), |t| t.dur)
}
/// A cut that shows what transitions look like: one between two pictures. The one that is meant when it is such a cut, else the nearest.
pub fn example(s: &Session) -> Option<(Id, Edge)> {
    let q = s.seq()?;
    let both = |(c, e): (Id, Edge)| -> Option<(Id, Edge)> {
        let (c, head) = pn_model::edit::home_of(q, c, e == Edge::Head);
        let (k, i, _) = q.find(c)?;
        (head && k.kind == pn_model::TrackKind::Video && k.adjacent_prev(i).is_some()).then_some((c, Edge::Head))
    };
    if let Some(c) = cut(s).and_then(both) {
        return Some(c);
    }
    // target tracks first, then any other, near the playhead
    let near = |t: &&pn_model::TrackRef| {
        (1..t.clips.len()).filter(|i| t.adjacent_prev(*i).is_some()).map(|i| ((t.clips[i].start - s.f.t).abs(), t.clips[i].id)).min()
    };
    let of = |target: bool| q.video.iter().filter(|t| t.target == target).filter_map(|t| near(&t)).min();
    of(true).or_else(|| of(false)).map(|b| (b.1, Edge::Head))
}
/// Name of a library item.
pub fn name(s: &Session, o: &Obj) -> String {
    match o {
        Obj::Preset(x) => preset_title(x),
        Obj::Lut(x) => super::colour::lut_name(x),
        o => favourites::name(s, o),
    }
}
/// What a thing of the library is called.
pub fn shown(o: &Obj) -> String {
    if let Obj::Preset(x) = o { preset_title(x) } else { String::new() }
}
pub fn preset_title(x: &str) -> String {
    if let Some(n) = pn_engine::library::shelf().name(x) {
        return n.to_string();
    }
    match x.split_once(':') {
        Some(("title", id)) => schemas::TITLE_PRESETS.iter().find(|t| t.id == id).map_or(id.into(), |t| pn_ui::i18n::pick(t.en, t.zh).to_string()),
        Some(("afx", id)) => schemas::audio_fx(id).map_or(id.into(), |f| schema_name(f).to_string()),
        Some(("transition", id)) if id.starts_with(TEMPLATE) => preset_name(x),
        Some(("transition", id)) => schemas::transition(id).map_or(id.into(), |f| schema_name(f).to_string()),
        Some(("generator", "adjustment")) => tr("browser.adjustment").text.into(),
        Some(("generator", id)) if id.starts_with(TEMPLATE) || pn_model::graphics::graphic(id).is_some() => preset_name(x),
        Some(("generator", id)) => schemas::generator(id).map_or(id.into(), |f| schema_name(f).to_string()),
        _ => preset_name(x),
    }
}
fn targets(s: &Session) -> Vec<Id> {
    s.target_clips().iter().map(|c| c.id).collect()
}
/// Double-click, ⌘⏎: into the target, the cut or at the playhead; a still becomes the reference.
pub fn open(s: &mut Session, ui: &mut Ui, o: &Obj) {
    if let Obj::Still(i) = o {
        s.viewer.reference = Reference::Still(*i);
        s.toggles.compare = true;
        return ui.repaint();
    }
    match command(s, o, &targets(s)) {
        Ok((tool, a)) => drop(bring(s, ui, o, tool, a)),
        Err(e) => {
            let hint = format!("{}: {e}", name(s, o));
            ui.set_hint(&hint);
        }
    }
}
/// The command of a library item as one step with its name; what it made is the selection.
fn bring(s: &mut Session, ui: &mut Ui, o: &Obj, tool: &str, mut a: Value) -> Option<Value> {
    let verb = crate::verbs::object::put(o);
    let what = match s.target_clips().as_slice() {
        [c] if tool != "place" => format!("{verb} · {} · {}", name(s, o), crate::objects::clip_name(c)),
        _ => format!("{verb} · {}", name(s, o)),
    };
    a["label"] = json!(what);
    let args = a.clone();
    let out = s.run(ui, tool, a)?;
    used(ui, o);
    made(s, tool, &args, &out.json);
    Some(out.json)
}
/// A title of the library on top at the playhead, with words of one's own: the new clip.
pub fn title(s: &mut Session, ui: &mut Ui, preset: &str, text: Option<&str>) -> Result<Option<Id>, &'static str> {
    let o = Obj::Preset(preset.into());
    let (tool, mut a) = command(s, &o, &[])?;
    if let Some(t) = text {
        a["source"]["params"] = json!({"text": t});
    }
    Ok(bring(s, ui, &o, tool, a).and_then(|out| crate::verbs::cut::placed(&out).first().copied()))
}
/// What opening a library item made, or changed, is the selection: it is what is adjusted next (12 of the interaction review; the same as after a drop).
fn made(s: &mut Session, tool: &str, args: &Value, out: &Value) {
    let list = |v: &Value| -> Vec<Id> { v.as_array().into_iter().flatten().filter_map(pn_commands::id_of).collect() };
    match tool {
        "fx" => {
            let q = s.seq().cloned();
            let home = |f: Id| {
                let q = q.as_ref()?;
                q.tracks().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().chain(c.afx.iter()).any(|e| e.id == f)).map(|c| c.id)
            };
            let v: Vec<Obj> = list(&out["fx"]).into_iter().map(|f| Obj::Fx(home(f).unwrap_or(0), f)).collect();
            if let Some(first) = v.first().cloned() {
                s.sel.set(v);
                s.sel.lead = Some(first.clone());
                s.sel.anchor = Some(first);
                s.sub.clear();
                s.held = true;
            }
        }
        "transition" => {
            let edge = if args["edge"] == "tail" { Edge::Tail } else { Edge::Head };
            if let Some(c) = args["clips"].as_array().and_then(|v| v.first()).and_then(pn_commands::id_of) {
                s.sel.replace(Obj::Transition(c, edge));
                s.sub.clear();
                s.held = true;
            }
        }
        "place" => {
            let ids = crate::verbs::cut::placed(out);
            crate::timeline::take_clips(s, &ids);
        }
        // a look changes clips; photos stay chosen
        _ => crate::timeline::take_clips(s, &list(if args["clips"].is_null() { &args["ids"] } else { &args["clips"] })),
    }
}
/// Shows in the viewer what opening would do (G-81).
pub fn preview(s: &mut Session, ui: &mut Ui, o: &Obj) {
    if s.f.playing || s.dragging() || ui.dragging_any() || off(ui, o) {
        return;
    }
    if let Obj::Lut(p) = o {
        // a file that is still being read is not previewed yet: the interface does not wait for a disk
        if s.app.engine.looks.ready(p) != Some(true) {
            return ui.repaint_after(0.05);
        }
    }
    let (o, mut clips) = (o.clone(), targets(s));
    clips.truncate(64);
    // a transition is seen in the middle of itself
    if let Ok((tool, a)) = command(s, &o, &clips) {
        let key = match &o {
            Obj::Lut(p) | Obj::Preset(p) => p.to_string(),
            o => s.addr(o),
        };
        let n = name(s, &o);
        // another place of the playhead, another project: another picture
        let key = format!("{key}|{}|{a}", s.f.rev);
        s.hover_preview(ui, &n, &key, tool, a);
    }
}
/// Looks and presets that are off: skipped by previews and by the keys, still there.
pub fn off(ui: &Ui, o: &Obj) -> bool {
    key_of(o).is_some_and(|k| list(ui, "browser/off").contains(&k))
}
pub fn set_off(ui: &mut Ui, o: &Obj, on: bool) {
    let Some(k) = key_of(o) else { return };
    let mut v = list(ui, "browser/off");
    v.retain(|x| *x != k);
    if on {
        v.push(k);
    }
    ui.persist.set("browser/off", v.join("\n"));
    ui.relayout();
}
pub fn all_off(ui: &Ui) -> Vec<String> {
    list(ui, "browser/off")
}
// ---------------------------------------------------------------- favourites and recents
/// Persistent id of a library item.
pub fn key_of(o: &Obj) -> Option<String> {
    match o {
        Obj::Preset(p) => Some(p.to_string()),
        Obj::Lut(p) => Some(format!("lut:{p}")),
        _ => None,
    }
}
pub fn from_key(k: &str) -> Obj {
    match k.strip_prefix("lut:") {
        Some(p) => Obj::Lut(p.into()),
        None => Obj::Preset(k.into()),
    }
}
fn list(ui: &Ui, key: &str) -> Vec<String> {
    ui.persist.get(key).map(|t| t.split('\n').filter(|x| !x.is_empty()).map(str::to_string).collect()).unwrap_or_default()
}
pub fn starred(ui: &Ui) -> Vec<String> {
    list(ui, "browser/starred")
}
pub fn star(ui: &mut Ui, o: &Obj) {
    let Some(k) = key_of(o) else { return };
    let mut v = starred(ui);
    match v.iter().position(|x| *x == k) {
        Some(i) => {
            v.remove(i);
        }
        None => v.push(k),
    }
    ui.persist.set("browser/starred", v.join("\n"));
    ui.relayout();
}
pub fn recent(ui: &Ui) -> Vec<String> {
    list(ui, "browser/recent")
}
/// The recent things as they were when their list came into view: a list does not change under the pointer (13 of the interaction review).
#[derive(Default)]
pub struct Recent {
    shown: Vec<String>,
    frame: u64,
}
impl Recent {
    /// In every frame that the list is drawn.
    pub fn get(&mut self, ui: &Ui) -> Vec<String> {
        self.of(ui, "browser/recent")
    }
    pub fn of(&mut self, ui: &Ui, key: &str) -> Vec<String> {
        let now = ui.frame_no();
        if self.frame == 0 || now > self.frame + 1 {
            self.shown = list(ui, key);
        }
        self.frame = now;
        self.shown.clone()
    }
}
pub fn used(ui: &mut Ui, o: &Obj) {
    let Some(k) = key_of(o) else { return };
    let mut v = recent(ui);
    v.retain(|x| *x != k);
    v.insert(0, k);
    v.truncate(24);
    ui.persist.set("browser/recent", v.join("\n"));
}
