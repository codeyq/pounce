//! The library of looks and presets: names, strength, order, what is out of the lists, presets of one's own.
use super::*;
use pn_engine::library::{self as lib, Item, Own, Shelf};
use pn_model::*;
use serde_json::Map;
use std::path::{Path, PathBuf};

pub fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "library", title: "Looks and presets", zh: "风格与预设", core: false, ro: false, destr: false, idem: false, ops: &["list", "save", "apply", "set", "reset", "order", "duplicate", "remove", "restore", "export", "import", "default"],
            desc: "What a person keeps about looks and presets, the same for every project. Keys: lut:<path>, lut:builtin:<id>, fx:<effect>, afx:<audio effect>, transition:<id>, title:<preset>, generator:<id>, own:<n> (a preset of one's own). op=list(kind?, text?) own presets and everything that was changed; save(name, from: fx:88 | clip:12 (title, generator; kind=fx or afx: all its effects, kept as one preset) | track:A1, track:V1, timeline, group:5, master (all of theirs) | track:S1 (look of captions) | transition of clip:12 with edge | clip:12 with kind=section and section: one section of its inspector, with its keyframes | or type: fx:gaussian_blur with values) makes a preset of one's own (effects with their keyframes, from the beginning of the clip, and their outlines), which is used by its key: fx(op=add, type), transition(op=preset_apply, preset), title(op=add or set, preset), subtitle(op=style, preset), place(source: preset or generator), a section: apply(keys, clips) writes it into clips: they have then what it says, and of that section nothing else ; set(keys, name?, mix? strength a LUT is applied with, values? of own presets) ; reset(keys) as delivered; order(keys in their new order) inside a list; duplicate(keys, folder?, name?) LUT files are copied in Pounce's library, presets become presets of one's own; remove(keys) own presets and LUT files of Pounce's library are kept aside, other LUTs are only out of the lists, built-in presets stay, a template of titles and graphics (generator:template:<name>) is kept aside; restore(keys?) puts back what was removed; export(keys, path .pouncepresets) own presets as a file, import(path, defaults? also takes over what they are the defaults of); default(keys: own:3 = its effect starts with it, fx:gaussian_blur = as delivered again).",
            schema: || obj(json!({"keys": strs("Library items."), "name": st("Name."), "mix": super::num("0..1"), "values": free("Parameters of an own preset."), "from": st("fx:88, clip:12, track:S1."), "edge": en(&["head", "tail"], "Transition of a clip."), "type": st("fx:gaussian_blur, title:lower_third, caption:karaoke ..."), "kind": st("Only this kind."), "section": st("transform, crop, composite, lens, stabilization, volume, pitch ..."), "clips": clips_s(), "text": st("Filter by name."), "folder": st("Folder of Pounce's LUT library for copies."), "path": st("File of presets."), "overwrite": boolean("Replace an existing file."), "defaults": boolean("import: take over the defaults of the file too."), "timeline": tl_s()})), run }.into(),
    ]
}
/// How a template of the library is called among its keys.
const TEMPLATE: &str = "generator:template:";
/// The template that a key names: a picture (as a generator), an effect, a transition.
fn template_of(key: &str) -> Option<&str> {
    ["generator:", "fx:", "transition:"].iter().find_map(|k| key.strip_prefix(k)).and_then(|k| k.strip_prefix("template:"))
}
fn library_folder() -> PathBuf {
    pn_engine::looks::library_folder()
}
pub(super) fn in_library(p: &Path) -> bool {
    p.starts_with(library_folder()) && !p.starts_with(library_folder().join(".Removed"))
}
fn own_json(s: &Shelf, o: &Own) -> Value {
    let mut v = json!({"key": o.key(), "name": o.name, "kind": o.kind, "type": o.base, "values": o.values});
    if !o.parts.is_empty() {
        v["effects"] = json!(o.parts);
        v.as_object_mut().map(|m| m.remove("values"));
    }
    if s.default_of(&o.base_key()).is_some_and(|d| d.id == o.id) {
        v["default"] = json!(true)
    }
    v
}
/// What Pounce calls a preset; Err when there is none.
pub(super) fn delivered(key: &str) -> Result<(String, String, String)> {
    let (k, id) = key.split_once(':').with_context(|| format!("'{key}' is not a key like fx:gaussian_blur"))?;
    if let Some(o) = lib::delivered().iter().find(|o| o.key() == key) {
        return Ok((o.kind.clone(), o.base.clone(), o.name.clone()));
    }
    let name = match k {
        "fx" => schemas::video_fx(id).or(schemas::audio_fx(id)).map(|s| s.en),
        "afx" => schemas::audio_fx(id).map(|s| s.en),
        "transition" => schemas::transition(id).map(|s| s.en),
        "generator" => schemas::generator(id).map(|s| s.en),
        "title" => schemas::TITLE_PRESETS.iter().find(|t| t.id == id).map(|t| t.en),
        "caption" => super::subtitles::looks().find(|l| *l == id),
        _ => None,
    }
    .with_context(|| format!("there is no preset {key}"))?;
    let k = if k == "fx" && schemas::video_fx(id).is_none() { "afx" } else { k };
    Ok((k.into(), id.into(), name.into()))
}
/// Parameters have to exist, and their values to fit.
fn checked(kind: &str, base: &str, v: &Map<String, Value>) -> Result<Map<String, Value>> {
    let s = match kind {
        "fx" => schemas::video_fx(base),
        "afx" => schemas::audio_fx(base),
        "transition" => schemas::transition(base),
        "generator" => schemas::generator(base),
        "section" => {
            let (s, group) = section_of(base)?;
            if let Some(k) = v.keys().find(|k| s.def(k).is_none_or(|d| d.group != group)) {
                bail!("{k} is not in the section {group}")
            }
            Some(s)
        }
        "lens" => Some(lens_schema()),
        _ => Some(schemas::title()),
    }
    .with_context(|| format!("there is no {kind} {base}"))?;
    let mut p = ParamSet::default();
    // a preset of a transition also has its length and its place on the cut
    let own = |k: &str| kind == "transition" && matches!(k, "duration" | "align");
    for (k, x) in v {
        if own(k) {
            ensure!(x.as_f64().is_some_and(|x| x >= 0.0), "{k} is a number");
            continue;
        }
        crate::value::set(&mut p, s, k, x, None, None)?
    }
    // as they are held, inside of their ranges; what was set to the value that it has by itself is kept as it was given
    let mut out = values(&p, s, has_keys(kind));
    for (k, x) in v.iter().filter(|(k, x)| !x.is_null() && (s.def(k).is_some() || own(k))) {
        out.entry(k.clone()).or_insert_with(|| x.clone());
    }
    Ok(out)
}
/// Effects and sections are kept with their keyframes, counted from the beginning of what is seen of the clip. What is drawn by itself (titles, generators,
/// transitions) is kept as values.
fn has_keys(kind: &str) -> bool {
    matches!(kind, "fx" | "afx" | "section")
}
/// Sections of the inspector of a clip: ("picture.transform" | "sound.volume"): the table and the group in it.
fn section_of(base: &str) -> Result<(&'static ParamSchema, &'static str)> {
    let (half, group) = base.split_once('.').unwrap_or(("", base));
    let s = match half {
        "picture" => schemas::clip_video(),
        "sound" => schemas::clip_audio(),
        _ => bail!("'{base}' is no section: picture.transform, sound.volume ..."),
    };
    let g = s.defs.iter().find(|d| d.group == group).map(|d| d.group).with_context(|| format!("there is no section '{group}': {}", sections(s).join(", ")))?;
    Ok((s, g))
}
fn sections(s: &ParamSchema) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = vec![];
    s.defs.iter().map(|d| d.group).for_each(|g| {
        if !v.contains(&g) {
            v.push(g)
        }
    });
    v
}
/// One section of a clip as a preset.
fn section(app: &App, a: &Args, from: &str) -> Result<Taken> {
    let q = app.seq(a)?;
    let id = match super::params::resolve(app, &q, from)? {
        super::params::Target::Clip(id) => id,
        _ => bail!("a section is one of a clip: {from} is none"),
    };
    let (t, _, c) = q.find(id).context("clip")?;
    let name = a.need("section")?;
    let sound = t.kind == TrackKind::Audio;
    let (s, set) = if sound { (schemas::clip_audio(), &c.audio) } else { (schemas::clip_video(), &c.video) };
    let g = sections(s).into_iter().find(|g| *g == name).with_context(|| format!("{} has no section '{name}': {}", cid(id), sections(s).join(", ")))?;
    let mut v = values(&moved(set, Time::ZERO - c.local_time(c.start)), s, true);
    v.retain(|k, _| s.def(k).is_some_and(|d| d.group == g));
    let title = c.name.trim();
    Ok(Taken::plain("section", &format!("{}.{g}", if sound { "sound" } else { "picture" }), v, &format!("{g} · {}", if title.is_empty() { "clip" } else { title })))
}
/// Clips get what presets of sections say, and of those sections nothing else.
fn apply(app: &App, a: &Args) -> Result<Value> {
    let q = app.seq(a)?;
    let (keys, clips) = (need_keys(a)?, a.need_clips("clips", app, &q)?);
    let shelf = lib::shelf();
    let list = keys
        .iter()
        .map(|k| {
            let o = shelf.own(k).with_context(|| format!("there is no preset {k}"))?;
            used(o);
            ensure!(o.kind == "section", "{k} is a preset of a {}: op=apply is for sections (fx, transition, title and place use the others)", o.kind);
            let (s, g) = section_of(&o.base)?;
            Ok((o.name.clone(), o.base.starts_with("sound."), s, g, o.values.clone()))
        })
        .collect::<Result<Vec<_>>>()?;
    let sound = |id: Id| q.find(id).is_some_and(|f| f.0.kind == TrackKind::Audio);
    for (name, of_sound, ..) in &list {
        ensure!(clips.iter().any(|c| sound(*c) == *of_sound), "'{name}' is of {}, and none of the clips is", if *of_sound { "sound" } else { "a picture" });
    }
    let (done, info) = app.mutate(a, "Apply preset", |p| {
        let mut done = vec![];
        for id in &clips {
            for (_, of_sound, s, g, v) in list.iter().filter(|l| l.1 == sound(*id)) {
                let c = p.clip_mut(q.id, *id)?;
                let from = c.local_time(c.start);
                let mut set = ParamSet::default();
                for (k, x) in v {
                    crate::value::set(&mut set, s, k, x, None, None)?
                }
                let set = moved(&set, from);
                let own = if *of_sound { &mut c.audio } else { &mut c.video };
                s.defs.iter().filter(|d| d.group == *g).for_each(|d| own.reset(d.id));
                own.merge(&set);
                done.push(cid(*id))
            }
        }
        Ok(done)
    })?;
    Ok(with(info, json!({"applied": done})))
}
/// What a lens does to a picture.
pub(super) fn lens_schema() -> &'static ParamSchema {
    use pn_model::ParamDef;
    static DEFS: std::sync::LazyLock<Vec<ParamDef>> = std::sync::LazyLock::new(|| {
        let of = |s: &'static ParamSchema, id: &str| s.def(id).cloned();
        let fringe = schemas::video_fx("chromatic_correction");
        let mut v: Vec<ParamDef> = ["distort", "distort_edge"].into_iter().filter_map(|k| of(schemas::clip_video(), k)).collect();
        v.extend(fringe.into_iter().flat_map(|s| ["red", "blue", "purple", "green", "radius"].into_iter().filter_map(move |k| of(s, k))));
        let text = |id: &'static str, en: &'static str, zh: &'static str| ParamDef { id, en, zh, ty: ParamType::Str, ..v[0].clone() };
        v.extend([text("camera", "Camera", "摄影机"), text("lens", "Lens", "镜头"), text("focal_length", "Focal length", "焦距"), text("frame_size", "Frame size", "画面尺寸"), text("frame_rate", "Frame rate", "帧率")].map(|d| ParamDef { def: [0.0; 4], ..d }));
        v
    });
    static S: std::sync::LazyLock<ParamSchema> = std::sync::LazyLock::new(|| ParamSchema { id: "lens", en: "Lens", zh: "镜头", category: "lens", flags: 0, defs: DEFS.as_slice() });
    &S
}
/// Values that differ from the default, as a preset keeps them: with keyframes, or with the value at their first.
fn values(p: &ParamSet, s: &'static ParamSchema, keys: bool) -> Map<String, Value> {
    let plain = |v: Value| if !keys && (v.get("keys").is_some() || v.get("axes").is_some()) { v["value"].clone() } else { v };
    let mut m: Map<String, Value> = p.to_view(s, None).as_object().cloned().unwrap_or_default().into_iter().map(|(k, v)| (k, plain(v))).filter(|x| !x.1.is_null()).collect();
    // a link names things of its project
    for v in m.values_mut().filter(|v| v.get("link").is_some()) {
        *v = v["value"].clone()
    }
    m.retain(|_, v| !v.is_null());
    m
}
/// Keyframes that count from another moment.
fn moved(p: &ParamSet, by: Time) -> ParamSet {
    let mut q = p.clone();
    if by != Time::ZERO {
        q.map_key_times(|t| t + by)
    }
    q
}
/// An effect as a preset keeps it. `from`: the moment its keyframes count from.
fn part_of(e: &Effect, audio: bool, from: Time) -> Result<lib::Part> {
    // (repaired samples are of a recording: by its number in this project nothing is found elsewhere)
    let mut own = e.clone();
    pn_model::samples::renamed(std::slice::from_mut(&mut own), &mut |_| None, &mut |_| None);
    let e = &own;
    let s = if audio { schemas::audio_fx(&e.kind) } else { schemas::video_fx(&e.kind) };
    let s = s.with_context(|| if e.kind == "comp" { "a composition is kept with title op=template_save, not as a preset of an effect".to_string() } else { format!("there is no effect '{}' here", e.kind) })?;
    let place = moved(&e.mask_params, Time::ZERO - from);
    let masks = e
        .masks
        .iter()
        .map(|m| {
            let mut m = pn_model::vector::VShape::clone(m);
            m.id = 0;
            m.states.iter_mut().for_each(|s| s.t = s.t - from);
            serde_json::to_value(m)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(lib::Part { base: e.kind.clone(), off: !e.enabled, values: values(&moved(&e.params, Time::ZERO - from), s, true), masks, place: values(&place, schemas::window(), true) })
}
/// The effect a part of a preset makes, on a clip whose picture begins at `from` of its own time. Ids of outlines are new.
pub(super) fn effect_of(p: &mut Project, x: &lib::Part, audio: bool, from: Time) -> Result<Effect> {
    let s = if audio { schemas::audio_fx(&x.base) } else { schemas::video_fx(&x.base) }.with_context(|| format!("there is no effect '{}' here", x.base))?;
    let mut e = Effect { enabled: !x.off, ..Effect::new(p.new_id(), &x.base) };
    let mut set = ParamSet::default();
    for (k, v) in &x.values {
        crate::value::set(&mut set, s, k, v, None, None)?
    }
    e.params = moved(&set, from);
    let mut place = ParamSet::default();
    for (k, v) in &x.place {
        crate::value::set(&mut place, schemas::window(), k, v, None, None)?
    }
    e.mask_params = moved(&place, from);
    for v in &x.masks {
        let m: pn_model::vector::VShape = serde_json::from_value(v.clone()).context("an outline of the preset cannot be read")?;
        let mut m = m.repaired().context("the preset has a damaged outline")?;
        m.id = p.new_id();
        m.states.iter_mut().for_each(|s| s.t = s.t + from);
        e.masks.push(Arc::new(m))
    }
    Ok(e)
}
/// A preset of what is drawn holds values: what is animated, and what a clip has beside its title or generator, is not in it.
fn not_in_a_preset(p: &ParamSet, c: Option<&Clip>) {
    let keyed: Vec<&str> = p.iter().filter(|v| v.keys.as_ref().is_some_and(|k| !k.is_empty())).map(|v| &*v.id).collect();
    if !keyed.is_empty() {
        crate::value::warn(format!("a preset holds values, not keys: {} {} keys and {} not in it", keyed.join(", "), if keyed.len() == 1 { "has" } else { "have" }, if keyed.len() == 1 { "is" } else { "are" }))
    }
    let Some(c) = c else { return };
    let mut more: Vec<String> = c.video.iter().filter(|v| !c.video.is_off(&v.id)).map(|v| v.id.to_string()).collect();
    if !c.fx.is_empty() {
        more.push(format!("{} effect{}", c.fx.len(), if c.fx.len() == 1 { "" } else { "s" }))
    }
    if c.grade.is_some() {
        more.push("its grade".into())
    }
    if !more.is_empty() {
        crate::value::warn(format!("of clip:{} the preset has what it shows, not {}", c.id, more.join(", ")))
    }
}
/// What a preset is made of.
struct Taken {
    kind: String,
    base: String,
    values: Map<String, Value>,
    name: String,
    parts: Vec<lib::Part>,
}
impl Taken {
    fn plain(kind: &str, base: &str, values: Map<String, Value>, name: &str) -> Taken {
        Taken { kind: kind.into(), base: base.into(), values, name: name.into(), parts: vec![] }
    }
    /// Effects, in their order. One that is nothing but its values is kept as that.
    fn stack(list: &[&Effect], audio: bool, from: Time, name: &str) -> Result<Taken> {
        let parts = list.iter().map(|e| part_of(e, audio, from)).collect::<Result<Vec<_>>>()?;
        let first = parts.first().context("there is no effect")?.clone();
        let plain = parts.len() == 1 && first.masks.is_empty() && first.place.is_empty() && !first.off;
        Ok(Taken { kind: if audio { "afx" } else { "fx" }.into(), base: first.base.clone(), values: first.values.clone(), name: name.into(), parts: if plain { vec![] } else { parts } })
    }
}
/// What of the timeline a preset is made of: an effect, all effects of a clip, a track, a title, a generator or a transition.
fn taken(app: &App, a: &Args, from: &str) -> Result<Taken> {
    let q = app.seq(a)?;
    let begin = |c: &Clip| c.local_time(c.start);
    // the whole stack of an owner
    let stack = match a.str("kind") {
        None | Some("") => None,
        Some("fx") => Some(false),
        Some("afx") => Some(true),
        Some("section") => return section(app, a, from),
        Some("lens") => bail!("a profile of a lens is kept with lens(op=save, clip)"),
        Some(k @ ("transition" | "title" | "generator" | "caption")) => {
            ensure!(!from.starts_with("fx:"), "{from} is an effect, not a {k}");
            None
        }
        Some(k) => bail!("kind: one of {}, not '{k}'", lib::KINDS.join(", ")),
    };
    if let Some(id) = from.strip_prefix("fx:").and_then(|x| x.parse::<Id>().ok()) {
        for t in q.tracks() {
            let sets = t.clips.iter().flat_map(|c| [(&c.fx, false, begin(c)), (&c.afx, true, begin(c))]).chain([(&t.afx, true, Time::ZERO)]);
            for (l, audio, at) in sets {
                if let Some(e) = l.iter().find(|e| e.id == id) {
                    let s = if audio { schemas::audio_fx(&e.kind) } else { schemas::video_fx(&e.kind) }.context("unknown effect")?;
                    return Taken::stack(&[e], audio, at, s.en);
                }
            }
        }
        let p = app.project();
        if let Some(e) = q.picture_fx().chain(p.groups.iter().flat_map(|g| &g.fx)).find(|e| e.id == id) {
            let s = schemas::video_fx(&e.kind).context("unknown effect")?;
            return Taken::stack(&[e], false, Time::ZERO, s.en);
        }
        if let Some(e) = q.mix_fx().find(|e| e.id == id) {
            let s = schemas::audio_fx(&e.kind).context("unknown effect")?;
            return Taken::stack(&[e], true, Time::ZERO, s.en);
        }
        bail!("there is no effect fx:{id}");
    }
    // what captions look like is their track's
    let caption = from.strip_prefix("track:").or_else(|| Some(from).filter(|f| f.starts_with('S')));
    if let Some(t) = caption.filter(|_| stack.is_none()).and_then(|t| q.subs.iter().find(|x| q.track_label(x.id) == t || t.parse::<Id>().is_ok_and(|i| i == x.id))) {
        let look = super::subtitles::look_of(&t.style).unwrap_or("plain");
        return Ok(Taken::plain("caption", look, super::subtitles::look_values(&t.style), &format!("{} look", q.track_label(t.id))));
    }
    // owners that are no clips: their effects are in the time of the timeline
    let id = match super::params::fx_owner(app, &q, from) {
        Ok(super::params::Target::Clip(c)) => c,
        Ok(o) => {
            let p = app.project();
            let (l, audio, name) = match o {
                super::params::Target::Track(t) => {
                    let t = q.track(t).with_context(|| format!("no {from}"))?;
                    let picture = t.kind == TrackKind::Video;
                    (if picture { t.fx.clone() } else { t.afx.clone() }, !picture, q.track_label(t.id))
                }
                super::params::Target::Timeline(_) => (q.fx.clone(), false, q.name.clone()),
                super::params::Target::Group(g) => p.groups.iter().find(|x| x.id == g).map(|x| (x.fx.clone(), false, x.name.clone())).context("no such group")?,
                super::params::Target::Master => (q.master_fx.clone(), true, "Master".into()),
                super::params::Target::Bus(b) => q.bus(b).map(|b| (b.afx.clone(), true, q.bus_label(b.id))).context("no such bus")?,
                _ => bail!("'{from}' is neither fx:88 nor clip:12 nor a track, bus, group, the timeline or the master"),
            };
            ensure!(!l.is_empty() || stack.is_some() || !matches!(o, super::params::Target::Track(_)), "{from} has no effects; a look of captions is made from a subtitle track (track:S1)");
            ensure!(!l.is_empty(), "{from} has no effects");
            return Taken::stack(&l.iter().collect::<Vec<_>>(), audio, Time::ZERO, &name);
        }
        Err(_) if caption.is_some_and(|t| t.starts_with('S')) => bail!("there is no subtitle track {}: a look of captions is made from one (track:S1)", caption.unwrap_or(from)),
        Err(_) => from.strip_prefix("clip:").unwrap_or(from).parse::<Id>().with_context(|| format!("'{from}' is neither fx:88 nor clip:12"))?,
    };
    let c = q.clip(id).with_context(|| format!("there is no clip:{id}"))?;
    if let Some(e) = a.str("edge") {
        let t = if e == "tail" { &c.tail } else { &c.head };
        let t = t.as_ref().with_context(|| format!("clip:{id} has no transition at its {e}"))?;
        let s = schemas::transition(&t.kind).context("unknown transition")?;
        not_in_a_preset(&t.params, None);
        let mut v = values(&t.params, s, false);
        // a picture is one of this project, a preset is for all
        v.remove("media");
        v.insert("duration".into(), json!(t.dur.secs()));
        v.insert("align".into(), json!(t.align));
        return Ok(Taken::plain("transition", &t.kind, v, s.en));
    }
    let drawn = matches!(c.kind, ClipKind::Title | ClipKind::Generator);
    if stack.is_some() || !drawn && a.str("kind").is_none() {
        // the stack of the picture, or of the sound
        let audio = stack.unwrap_or(c.fx.is_empty() && !c.afx.is_empty());
        let l: Vec<&Effect> = if audio { &c.afx } else { &c.fx }.iter().collect();
        ensure!(!l.is_empty(), "clip:{id} has no effects of its {}; titles, generators and effects are kept as presets", if audio { "sound" } else { "picture" });
        return Taken::stack(&l, audio, begin(c), &c.name);
    }
    not_in_a_preset(&c.gen_params, Some(c));
    match c.kind {
        ClipKind::Title => {
            // it is laid over the basic title when it is placed: what that one has and this one has not is a value of it too
            let s = schemas::title();
            let mut v = values(&c.gen_params, s, false);
            for (w, h) in [(16, 9), (9, 16), (1, 1)] {
                let basic = pn_render::titles::preset_for("basic", w, h).context("the preset 'basic' is damaged")?;
                for d in basic.iter().filter_map(|x| s.def(&x.id)) {
                    v.entry(d.id).or_insert_with(|| if d.ty == ParamType::Str { json!("") } else { value_json(d, &d.def) });
                }
            }
            Ok(Taken::plain("title", "basic", v, &c.name))
        }
        ClipKind::Generator => {
            let s = schemas::generator(&c.generator).context("unknown generator")?;
            Ok(Taken::plain("generator", &c.generator, values(&c.gen_params, s, false), s.en))
        }
        _ => bail!("clip:{id} is neither a title nor a generator; kind=fx or afx keeps its effects"),
    }
}
/// The parts of a stack, each held inside of its ranges.
fn checked_parts(kind: &str, parts: &[lib::Part]) -> Result<Vec<lib::Part>> {
    ensure!(parts.len() <= 100, "{} effects are too many for one preset", parts.len());
    parts
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let mut x = x.clone();
            x.values = checked(kind, &x.base, &x.values).with_context(|| format!("effect {}", i + 1))?;
            let whole = |m: &Value| serde_json::from_value::<pn_model::vector::VShape>(m.clone()).is_ok_and(|m| m.repaired().is_some());
            ensure!(x.masks.iter().all(whole), "effect {}: a damaged outline", i + 1);
            let mut p = ParamSet::default();
            for (k, v) in &x.place {
                crate::value::set(&mut p, schemas::window(), k, v, None, None).with_context(|| format!("effect {}: place of its outlines", i + 1))?
            }
            Ok(x)
        })
        .collect()
}
/// Presets as a file that another Mac can read.
const FILE: &str = "presets";
fn export(app: &App, a: &Args) -> Result<Value> {
    let keys = need_keys(a)?;
    let shelf = lib::shelf();
    let mut out = vec![];
    for k in &keys {
        let o = shelf.own(k).filter(|o| o.delivered.is_none()).with_context(|| format!("{k} is no preset of one's own: what is delivered is on every Mac (duplicate makes one of it)"))?;
        let mut v = json!(o);
        v.as_object_mut().map(|m| m.remove("id"));
        v["default"] = json!(shelf.defaults.get(&o.base_key()) == Some(&o.id));
        out.push(v)
    }
    let path = crate::files::target(a, crate::files::OWN_PRESET)?;
    let text = serde_json::to_vec_pretty(&json!({"pounce": FILE, "version": 1, "presets": out}))?;
    crate::files::put(app, a, &path, &text)?;
    Ok(json!({"path": path, "presets": keys}))
}
/// What is in a file of presets; everything has to be of this version and fit, or nothing comes in.
fn import(a: &Args) -> Result<Value> {
    let path = abs_path(a.need("path")?);
    let text = pn_base::bounded::read(&path, 16 << 20).with_context(|| format!("cannot read {}", path.display()))?;
    let v: Value = serde_json::from_slice(&text).with_context(|| format!("{} is no file of presets", path.display()))?;
    ensure!(v["pounce"] == FILE, "{} is no file of presets", path.display());
    ensure!(v["version"].as_u64().is_some_and(|v| v <= 1), "{} was made by a later version", path.display());
    let mut list: Vec<(Own, bool)> = vec![];
    for (i, x) in v["presets"].as_array().context("the file has no presets")?.iter().enumerate() {
        let what = || format!("preset {} ({})", i + 1, x["name"].as_str().unwrap_or("without a name"));
        let mut o: Own = serde_json::from_value(x.clone()).with_context(what)?;
        ensure!(lib::KINDS.contains(&o.kind.as_str()), "{}: kind '{}' is none of {}", what(), o.kind, lib::KINDS.join(", "));
        o.values = checked(&o.kind, &o.base, &o.values).with_context(what)?;
        o.parts = checked_parts(&o.kind, &o.parts).with_context(what)?;
        list.push((o, x["default"] == true))
    }
    ensure!(!list.is_empty(), "the file has no presets");
    let standard = a.bool("defaults") == Some(true);
    let made = edit(|s| {
        let mut made = vec![];
        for (o, default) in &list {
            let key = s.add(&o.kind, &o.base, &o.name, o.values.clone())?;
            let mine = s.own_mut(&key)?;
            mine.parts = o.parts.clone();
            let (id, base) = (mine.id, mine.base_key());
            if standard && *default {
                s.defaults.insert(base, id);
            }
            made.push(key)
        }
        Ok(made)
    })?;
    let s = lib::shelf();
    Ok(json!({"made": made.iter().filter_map(|k| s.own(k)).map(|o| own_json(&s, o)).collect::<Vec<_>>()}))
}
/// op=default: the preset an effect starts with; the key of the effect itself: as it was delivered.
fn default(a: &Args) -> Result<Value> {
    let keys = need_keys(a)?;
    let set = edit(|s| {
        let mut out = Map::new();
        for k in &keys {
            match s.own(k).cloned() {
                Some(o) => {
                    ensure!(o.delivered.is_none(), "{k} is delivered: duplicate it, then the copy can be what {} starts with", o.base);
                    ensure!(has_keys(&o.kind), "{k} is a preset of a {}: defaults are of effects (a transition has transition op=preset_save, default)", o.kind);
                    ensure!(o.parts.is_empty(), "{k} '{}' is a stack of {} effects: one effect cannot start with it", o.name, o.parts.len());
                    s.defaults.insert(o.base_key(), o.id);
                    out.insert(o.base_key(), json!(k));
                }
                None => {
                    let (kind, base, _) = delivered(k)?;
                    ensure!(has_keys(&kind), "{k} is no effect");
                    s.defaults.remove(&format!("{kind}:{base}"));
                    out.insert(format!("{kind}:{base}"), Value::Null);
                }
            }
        }
        Ok(out)
    })?;
    Ok(json!({"defaults": set}))
}
/// A preset of one's own, named where one of this kind is taken.
pub(super) fn own_of(kind: &str, name: &str) -> Result<Option<Own>> {
    if !name.starts_with("own:") {
        return Ok(None);
    }
    let o = lib::shelf().own(name).filter(|o| o.kind == kind).cloned();
    let o = o.with_context(|| format!("there is no preset {name} of a {kind}; library(op=list, kind={kind}) lists one's own"))?;
    used(&o);
    Ok(Some(o))
}
/// What a preset of one's own does, by which who made it is known (`makers::library_kept`): what it is of, its values and its parts.
fn what(o: &Own) -> Vec<u8> {
    crate::makers::entry(&json!([o.kind, o.base, o.values, o.parts]))
}
/// That an effect starts with a preset of one's own (`Shelf::defaults`).
fn default_entry(of: &str, id: u64) -> Vec<u8> {
    crate::makers::entry(&json!(["default", of, id]))
}
/// `pn_engine::library::edit`, and whoever changes a preset of one's own (lens profiles too) or what an effect starts with has made it
/// (`makers::library_kept`). Every change of the shelf of a command goes through here.
pub(crate) fn edit<T>(f: impl FnOnce(&mut Shelf) -> Result<T>) -> Result<T> {
    let before = lib::shelf();
    let r = lib::edit(f)?;
    let after = lib::shelf();
    for o in after.own.iter().filter(|o| o.delivered.is_none() && !before.own.contains(o)) {
        crate::makers::library_kept("Library.json", &what(o), &[])
    }
    for (of, id) in after.defaults.iter().filter(|(of, id)| before.defaults.get(*of) != Some(*id)) {
        crate::makers::library_kept("Library.json", &default_entry(of, *id), &[])
    }
    Ok(r)
}
/// A preset of one's own that a call takes: what is made of it is also of the agents who made it.
pub(crate) fn used(o: &Own) {
    if o.delivered.is_none() {
        crate::makers::library_used("Library.json", &what(o))
    }
}
/// The same of a preset that an effect starts with: of who made it, and of who made it the one it starts with.
pub(crate) fn used_by_default(of: &str, o: &Own) {
    used(o);
    crate::makers::library_used("Library.json", &default_entry(of, o.id))
}
fn need_keys(a: &Args) -> Result<Vec<String>> {
    let v = a.strings("keys");
    ensure!(!v.is_empty(), "'keys' is required");
    Ok(v)
}
/// A copy of a LUT as a file of the library: beside it, or in a folder of the library.
pub(super) fn copy_lut(path: &str, folder: Option<&str>) -> Result<PathBuf> {
    let root = library_folder();
    let from = if path.starts_with("builtin:") { PathBuf::from(path) } else { abs_path(path) };
    let dir = match folder {
        Some(d) => {
            let d = if d.is_empty() { root.clone() } else if d.starts_with(['/', '~']) { abs_path(d) } else { root.join(d) };
            ensure!(d.starts_with(&root) && !d.starts_with(root.join(".Removed")) && !d.components().any(|c| c == std::path::Component::ParentDir), "{} is not in Pounce's library ({})", d.display(), root.display());
            d
        }
        None if in_library(&from) => from.parent().unwrap_or(&root).to_path_buf(),
        None => root.clone(),
    };
    std::fs::create_dir_all(&dir)?;
    // (whoever copies it into the library has made the copy: `makers`)
    let kept = |f: Result<PathBuf>| f.inspect(|f| crate::makers::file_kept("LUTs", f, &[]));
    kept(match path.strip_prefix("builtin:") {
        Some(id) => {
            let l = pn_color::looks::builtin(id).with_context(|| format!("there is no built-in look {id}"))?;
            pn_base::write_output(&dir.join(format!("{id}.cube")), l.to_cube().as_bytes(), pn_base::Taken::Number)
        }
        None => {
            // nothing else comes into the library by this
            pn_color::Lut::load(&from).with_context(|| format!("{} is not a LUT that can be copied", from.display()))?;
            let data = pn_base::bounded::read(&from, pn_color::lut::MOST).with_context(|| format!("{} could not be copied", from.display()))?;
            pn_base::write_output(&dir.join(from.file_name().context("not a file")?), &data, pn_base::Taken::Number)
        }
    })
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let out = match a.op() {
        "list" => {
            let s = lib::shelf();
            let (kind, text) = (a.str("kind").unwrap_or(""), sys::folded(a.str("text").unwrap_or("")));
            let own: Vec<Value> = s.own.iter().filter(|o| (kind.is_empty() || o.kind == kind) && sys::folded(&o.name).contains(&*text)).map(|o| own_json(&s, o)).collect();
            let built: Vec<Value> = lib::delivered().iter().filter(|o| (kind.is_empty() || o.kind == kind) && sys::folded(&o.name).contains(&*text)).map(|o| own_json(&s, o)).collect();
            json!({"own": own, "delivered": built, "changed": s.items, "removed": s.removed.iter().map(|o| own_json(&s, o)).collect::<Vec<_>>()})
        }
        "save" => {
            let mut t = match (a.str("from"), a.str("type")) {
                (Some(f), _) => taken(app, a, f)?,
                (None, Some(t)) => {
                    let (k, b, n) = delivered(t)?;
                    let v = if k == "caption" { super::subtitles::look_map(&b)? } else { Map::new() };
                    Taken::plain(&k, &b, v, &n)
                }
                _ => bail!("'from' or 'type' is required"),
            };
            if let Some(v) = a.get("values").and_then(|v| v.as_object()) {
                ensure!(t.parts.len() < 2, "values: of a stack of {} effects it is not said whose they are", t.parts.len());
                t.values.extend(v.clone());
                if let Some(x) = t.parts.first_mut() {
                    x.values.extend(v.clone())
                }
            }
            let vals = checked(&t.kind, &t.base, &t.values)?;
            let parts = checked_parts(&t.kind, &t.parts)?;
            let key = edit(|s| {
                let key = s.add(&t.kind, &t.base, a.str("name").unwrap_or(&t.name), vals)?;
                s.own_mut(&key)?.parts = parts;
                Ok(key)
            })?;
            let s = lib::shelf();
            own_json(&s, s.own(&key).context("not saved")?)
        }
        "apply" => apply(app, a)?,
        "export" => export(app, a)?,
        "import" => import(a)?,
        "default" => default(a)?,
        "set" => {
            let keys = need_keys(a)?;
            let vals = a.get("values").and_then(|v| v.as_object()).cloned();
            edit(|s| {
                for k in &keys {
                    there(s, k)?;
                    if let Some(v) = &vals {
                        let o = s.own_mut(k).with_context(|| format!("{k} stays as delivered; duplicate it first"))?;
                        let (kind, base) = (o.kind.clone(), o.base.clone());
                        ensure!(o.parts.is_empty(), "{k} is a stack of {} effects: it is saved again from a clip", o.parts.len());
                        o.values = checked(&kind, &base, v).with_context(|| format!("the values do not fit {k}"))?;
                    }
                    if let Some(n) = a.str("name") {
                        if let Ok(o) = s.own_mut(k) {
                            ensure!(!n.trim().is_empty(), "a preset needs a name");
                            o.name = n.trim().into();
                        } else {
                            known(s, k)?;
                            s.items.entry(k.clone()).or_default().name = n.trim().into();
                        }
                    }
                    if let Some(m) = super::color::share(a, "mix")? {
                        ensure!(k.starts_with("lut:"), "only a LUT has a strength");
                        s.items.entry(k.clone()).or_default().mix = (m < 1.0).then_some(m);
                    }
                }
                Ok(())
            })?;
            json!({"changed": keys})
        }
        "reset" => {
            let keys = need_keys(a)?;
            edit(|s| {
                for k in &keys {
                    there(s, k)?;
                    if let Ok(o) = s.own_mut(k) {
                        o.values.clear();
                        o.parts.clear();
                    }
                    // what is out of the lists is put back by restore
                    if let Some(i) = s.items.get_mut(k) {
                        *i = Item { hidden: i.hidden, ..Item::default() };
                    }
                }
                Ok(())
            })?;
            json!({"changed": keys})
        }
        "order" => {
            let keys = need_keys(a)?;
            edit(|s| {
                for (i, k) in keys.iter().enumerate() {
                    there(s, k)?;
                    s.items.entry(k.clone()).or_default().place = Some(i as u32);
                }
                Ok(())
            })?;
            json!({"changed": keys})
        }
        "duplicate" => {
            let keys = need_keys(a)?;
            let mut made = vec![];
            for k in &keys {
                match k.strip_prefix("lut:") {
                    Some(p) => {
                        let to = copy_lut(p, a.str("folder"))?;
                        let to = format!("lut:{}", to.to_string_lossy());
                        edit(|s| {
                            let had = s.item(k).cloned();
                            // the file of a delivered look is named with its id: what people call it is told
                            if had.is_some() || a.str("name").is_some() {
                                let mut i = Item { place: None, hidden: false, ..had.unwrap_or_default() };
                                if let Some(n) = a.str("name") {
                                    i.name = n.into();
                                }
                                s.items.insert(to.clone(), i);
                            }
                            Ok(())
                        })?;
                        made.push(to);
                    }
                    None => {
                        let given = a.str("name").map(str::to_string);
                        made.push(edit(|s| {
                            if let Some(o) = s.own(k).cloned() {
                                let key = s.add(&o.kind, &o.base, given.as_deref().unwrap_or(&o.name), o.values)?;
                                s.own_mut(&key)?.parts = o.parts;
                                return Ok(key);
                            }
                            let (kind, base, name) = delivered(k)?;
                            let name = given.or_else(|| s.name(k).map(str::to_string)).unwrap_or(name);
                            s.add(&kind, &base, &name, Map::new())
                        })?)
                    }
                }
            }
            app.engine.looks.refresh(&app.project());
            json!({"made": made})
        }
        "remove" => {
            let keys = need_keys(a)?;
            let (mut removed, mut hidden, mut files, mut templates) = (vec![], vec![], vec![], vec![]);
            for k in &keys {
                match k.strip_prefix("lut:") {
                    Some(p) if !p.starts_with("builtin:") && in_library(&abs_path(p)) => files.push(p.to_string()),
                    Some(_) => hidden.push(k.clone()),
                    None if template_of(k).is_some() => {
                        super::title_templates::has(template_of(k).unwrap_or(""))?;
                        if !templates.contains(k) {
                            templates.push(k.clone())
                        }
                    }
                    None => {
                        ensure!(k.starts_with("own:"), "{k} is built in and stays; it can be switched off");
                        removed.push(k.clone())
                    }
                }
            }
            edit(|s| {
                for k in &removed {
                    let o = s.own_mut(k)?.clone();
                    s.own.retain(|x| x.id != o.id);
                    s.items.remove(k);
                    s.removed.push(o);
                }
                for k in &hidden {
                    s.items.entry(k.clone()).or_default().hidden = true;
                }
                Ok(())
            })?;
            for k in &templates {
                super::title_templates::take_out(template_of(k).unwrap_or(""))?
            }
            let mut o = json!({"removed_presets": removed, "hidden": hidden});
            if !templates.is_empty() {
                o["templates"] = json!(templates)
            }
            if !files.is_empty() {
                o["removed"] = app.call(&Ctx::none(), "lut", json!({"op": "remove", "paths": files}))?.json["removed"].clone();
            }
            o
        }
        "restore" => {
            let keys = a.strings("keys");
            // (first: what cannot be done is refused before anything else comes back)
            let names: Vec<&str> = keys.iter().filter_map(|k| template_of(k)).collect();
            let templates = super::title_templates::bring_back((!keys.is_empty()).then_some(&names))?;
            let wanted = |k: &str| keys.is_empty() || keys.iter().any(|x| x == k);
            let (own, shown) = edit(|s| {
                let (back, rest): (Vec<Own>, Vec<Own>) = std::mem::take(&mut s.removed).into_iter().partition(|o| wanted(&o.key()));
                s.removed = rest;
                let own: Vec<String> = back.iter().map(Own::key).collect();
                s.own.extend(back);
                s.own.sort_by_key(|o| o.id);
                let mut shown = vec![];
                for (k, i) in s.items.iter_mut().filter(|(k, i)| i.hidden && wanted(k)) {
                    i.hidden = false;
                    shown.push(k.clone());
                }
                Ok((own, shown))
            })?;
            let files: Vec<&str> = keys.iter().filter_map(|k| k.strip_prefix("lut:")).filter(|p| !p.starts_with("builtin:") && in_library(Path::new(p))).collect();
            let mut o = json!({"presets": own, "shown": shown});
            if !templates.is_empty() {
                o["templates"] = json!(templates.iter().map(|n| format!("{TEMPLATE}{n}")).collect::<Vec<_>>())
            }
            if keys.is_empty() || !files.is_empty() {
                let mut b = json!({"op": "restore"});
                if !files.is_empty() {
                    b["paths"] = json!(files);
                }
                o["files"] = app.call(&Ctx::none(), "lut", b)?.json;
            }
            o
        }
        o => bail!("unknown op '{o}'"),
    };
    Ok(out.into())
}
/// What is not there is not changed, and not said to be. (The window lists more kinds of things than a person keeps presets of.)
fn there(s: &Shelf, k: &str) -> Result<()> {
    if pn_model::actor() == "person" { Ok(()) } else { known(s, k) }
}
/// A name is only given to what exists.
fn known(s: &Shelf, k: &str) -> Result<()> {
    if s.own(k).is_some() || k.starts_with("lut:") {
        return Ok(());
    }
    delivered(k).map(drop)
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_engine::Engine;
    fn call(app: &App, a: Value) -> Result<Value> {
        app.call(&Ctx::none(), "library", a).map(|o| o.json)
    }
    /// Own presets: saved from an effect, copied, renamed, reset, removed and put back; what is delivered stays.
    #[test]
    fn presets() {
        if std::env::var_os("POUNCE_HOME").is_none() {
            return;
        }
        let mut p = Project::default();
        let (clip, fx) = (p.new_id(), p.new_id());
        let mut e = Effect::new(fx, "gaussian_blur");
        e.params.set_json(schemas::video_fx("gaussian_blur").unwrap(), schemas::video_fx("gaussian_blur").unwrap().defs[0].id, &json!(42.0), None).unwrap();
        let t = Track { id: p.new_id(), clips: vec![Arc::new(Clip { id: clip, dur: Time::SECOND, fx: vec![e], ..Default::default() })], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { video: vec![Arc::new(t)], ..Default::default() });
        let app = App::new(Engine::with(Document::new(p)));
        // (its end is marked: "Dream 324" would find what a run of process 32481 left, when that was ended in the middle)
        let name = format!("Dream {}.", std::process::id());
        let o = call(&app, json!({"op": "save", "from": format!("fx:{fx}"), "name": name})).unwrap();
        let key = o["key"].as_str().unwrap().to_string();
        let id = schemas::video_fx("gaussian_blur").unwrap().defs[0].id;
        assert_eq!(o["values"][id].as_f64(), Some(42.0), "{o}");
        let c = call(&app, json!({"op": "duplicate", "keys": [key, "fx:gaussian_blur"]})).unwrap();
        let made: Vec<String> = serde_json::from_value(c["made"].clone()).unwrap();
        let l = call(&app, json!({"op": "list", "text": name})).unwrap();
        assert_eq!(l["own"].as_array().unwrap().len(), 2, "{l}");
        assert_eq!(l["own"][1]["values"][id].as_f64(), Some(42.0));
        call(&app, json!({"op": "set", "keys": [made[0]], "name": format!("{name} soft"), "values": {id: 7.0}})).unwrap();
        assert!(call(&app, json!({"op": "set", "keys": [made[0]], "values": {"nothing": 1}})).is_err());
        assert!(call(&app, json!({"op": "set", "keys": ["fx:gaussian_blur"], "values": {id: 7.0}})).is_err(), "delivered presets stay");
        assert!(call(&app, json!({"op": "remove", "keys": ["fx:gaussian_blur"]})).is_err());
        assert_eq!(lib::shelf().own(&made[0]).unwrap().values[id].as_f64(), Some(7.0));
        call(&app, json!({"op": "reset", "keys": [made[0]]})).unwrap();
        assert!(lib::shelf().own(&made[0]).unwrap().values.is_empty());
        call(&app, json!({"op": "order", "keys": [made[0], key]})).unwrap();
        assert!(lib::shelf().place(&made[0]) < lib::shelf().place(&key));
        call(&app, json!({"op": "remove", "keys": [key, made[0], made[1]]})).unwrap();
        assert!(lib::shelf().own(&key).is_none());
        call(&app, json!({"op": "restore", "keys": [key]})).unwrap();
        assert_eq!(lib::shelf().own(&key).unwrap().name, name);
        call(&app, json!({"op": "remove", "keys": [key]})).unwrap();
    }
    /// LUTs: a strength, a name, a copy in the library, out of the lists and back.
    #[test]
    fn looks() {
        if std::env::var_os("POUNCE_HOME").is_none() {
            return;
        }
        let app = App::new(Engine::with(Document::new(Project::default())));
        let id = pn_color::looks::LOOKS[0].id;
        let k = format!("lut:builtin:{id}");
        call(&app, json!({"op": "set", "keys": [k], "mix": 0.4, "name": "Mine"})).unwrap();
        assert_eq!((lib::shelf().mix(&format!("builtin:{id}")), lib::shelf().name(&k)), (0.4, Some("Mine")));
        let c = call(&app, json!({"op": "duplicate", "keys": [k]})).unwrap();
        let copy = c["made"][0].as_str().unwrap().to_string();
        let path = copy.strip_prefix("lut:").unwrap().to_string();
        assert!(in_library(Path::new(&path)));
        let (a, b) = (pn_color::Lut::load(Path::new(&path)).unwrap(), pn_color::looks::builtin(id).unwrap());
        for v in [[0.1f32, 0.5, 0.9], [0.7, 0.2, 0.3]] {
            let (x, y) = (a.sample(v), b.sample(v));
            assert!((0..3).all(|i| (x[i] - y[i]).abs() < 1e-4), "{x:?} {y:?}");
        }
        // the strength goes with the copy
        assert_eq!(lib::shelf().mix(&path), 0.4);
        call(&app, json!({"op": "remove", "keys": [k, copy]})).unwrap();
        assert!(lib::shelf().hidden(&k) && !Path::new(&path).exists());
        call(&app, json!({"op": "restore", "keys": [k, copy]})).unwrap();
        assert!(!lib::shelf().hidden(&k) && Path::new(&path).exists());
        call(&app, json!({"op": "reset", "keys": [k, copy]})).unwrap();
        assert_eq!((lib::shelf().mix(&path), lib::shelf().name(&k)), (1.0, None));
        assert!(call(&app, json!({"op": "duplicate", "keys": [k], "folder": "../x"})).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
