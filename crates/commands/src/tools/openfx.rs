//! OpenFX plug-ins: what is installed, looking at a bundle, folders, the blocklist, and the overlay of an effect (what it draws, the pen).
use super::params::Target;
use super::*;
use ofx::Kind;
use pn_media::ofx;

mod hears;
pub(crate) use hears::{Waiting, answered, asks, editing, followed, listen, pictured};

/// So long a command waits for a plug-in that draws a picture, where it only wants to know what lies over it.
const MOMENT: std::time::Duration = std::time::Duration::from_millis(100);

const OPS: &[&str] = &["list", "look", "folders", "allow", "block", "state", "overlay", "pen", "press"];
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "openfx", title: "OpenFX plug-ins", zh: "OpenFX 插件", core: false, ro: false, destr: false, idem: true, ops: OPS,
            desc: "OpenFX plug-ins (image effects of versions 1.4 and 1.5), each effect hosted in a helper process of its own; pictures cross in shared memory, as Metal buffers where the plug-in renders with Metal. Each is a program of another maker: Pounce uses those in /Library/OFX/Plugins and in folders that the person at this Mac added in its settings (Settings > Plug-ins), and no others. op=list(text?) looks at new bundles there, each in a helper, and lists the plug-ins: what each is (effect, transition, generator), usable, why not, blocked ; look(id or bundle, again?) describes a bundle of these folders again: parameters, Metal, overlay, colour management ; folders(folders?) the folders; the list replaces those that were added: the person alone adds one or takes one away ; allow(id) a blocked plug-in is tried again ; block(id, why?) ; state(fx?) what is blocked and why, bundles that nobody has looked at (new), the helpers that run ; overlay(fx, pixel?) what its overlay draws at the playhead, in pixels of the frame (busy: it is making a picture, ask again) ; pen(fx, phase=down|move|up, xy, pixel?) the pen of the viewer on its overlay: what the plug-in sets is set in the project (a person's stroke is one step of undo) ; press(fx, param) presses a button of the plug-in (fx: also generator:12, transition:12.head): what it sets then is set in the project. pixel: pixels of the frame per pixel of the screen (default 1). Add one with fx(op=add, target, type=\"ofx:<id>\"), transition(op=set, type=\"ofx:<id>\") or a source {kind: generator, generator: \"ofx:<id>\"}; its parameters are then set, keyed and shown like those of any other, and what it sets in answer is in the same step. An effect with a second picture has the parameter media (\"media:7\"). A plug-in that crashes or does not answer leaves the picture as it was, frame_get says why, nothing is saved or rendered without it, and it is blocked until its bundle changes or op=allow.",
            schema: || obj(json!({"id": st("Plug-in id, \"ofx:uk.co.thefoundry.BasicGainPlugin\" or without ofx:."), "bundle": st("Path of an .ofx.bundle."), "text": st("Filter by name, id or group."), "again": boolean("Describe it even when it is known."), "folders": strs("Folders that the person added."), "why": st("block: the reason that is kept."), "fx": st("Effect id fx:88."), "phase": en(&["down", "move", "up"], "pen: down, move, up."), "xy": nums("pen: [x, y] in pixels of the frame, from its top left."), "pixel": num("overlay, pen: pixels of the frame per pixel of the screen (default 1)."), "param": st("press: the id of a button of the plug-in."), "timeline": tl_s()})), run }.into(),
    ]
}
fn word(k: Kind) -> &'static str {
    k.word()
}
/// A plug-in that is several things is one row, with what it is.
fn rows(l: &[ofx::Plugin]) -> Vec<Value> {
    let mut out: Vec<(String, Value)> = vec![];
    for p in l {
        match out.iter_mut().find(|o| o.0 == p.id) {
            Some((_, o)) => o["is"].as_array_mut().into_iter().for_each(|a| a.push(json!(word(p.kind)))),
            None => out.push((p.id.clone(), plugin_json(p))),
        }
    }
    out.into_iter().map(|o| o.1).collect()
}
fn plugin_json(p: &ofx::Plugin) -> Value {
    let blocked = ofx::blocked(&p.id);
    let mut o = json!({"id": p.id, "effect": p.effect(), "name": p.label, "is": [word(p.kind)], "group": p.group, "bundle": p.bundle, "version": format!("{}.{}", p.version[0], p.version[1]), "usable": p.problem.is_empty() && blocked.is_none(), "metal": p.metal, "overlay": p.overlay, "colour_management": !p.colour.is_empty(), "params": p.params.iter().filter(|x| x.valued() && !x.secret).count()});
    if !p.problem.is_empty() {
        o["problem"] = json!(p.problem)
    }
    if let Some(b) = blocked {
        o["blocked"] = json!(b.why)
    }
    o
}
fn param_json(x: &ofx::Param) -> Value {
    let mut o = json!({"id": x.pid, "name": if x.label.is_empty() { &x.name } else { &x.label }, "type": x.ty.trim_start_matches("OfxParamType")});
    for (k, v) in [("default", &x.def), ("min", &x.min), ("max", &x.max)] {
        if !v.is_empty() && v.iter().all(|f| f.abs() < 1e30) {
            o[k] = json!(v)
        }
    }
    if x.normalised {
        o["unit"] = json!("%");
        o["of"] = json!("the frame")
    }
    if !x.choices.is_empty() {
        // (a choice with a name is kept by it)
        o["choices"] = json!(if x.enums.is_empty() { &x.choices } else { &x.enums })
    }
    if !x.text.is_empty() {
        o["default"] = json!(x.text)
    }
    if !x.hint.is_empty() {
        o["hint"] = json!(x.hint)
    }
    o
}
/// Every plug-in of the folders (bundles are described once per version of their binary).
fn all() -> Vec<ofx::Plugin> {
    let mut out = vec![];
    for b in ofx::installed() {
        match ofx::probe(&b, false) {
            Ok(v) => out.extend(v),
            Err(e) => out.push(ofx::Plugin { id: format!("bundle:{}", b.display()), bundle: b.clone(), label: b.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()), problem: format!("{e:#}"), ..Default::default() }),
        }
    }
    out
}
/// The plug-in of an effect id (`ofx:<id>`) that somebody asks for, looking at the folders when it is not known yet.
pub(super) fn find(kind: &str) -> Result<Arc<ofx::Plugin>> {
    ensure!(ofx::known(kind).is_some() || ofx::available(), "OpenFX plug-ins cannot be hosted here: there is no helper program");
    ofx::find(kind).with_context(|| none(kind))
}
fn none(kind: &str) -> String {
    let dirs = ofx::folders().iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(", ");
    format!("there is no OpenFX plug-in {} in the folders of OpenFX ({dirs}); the person at this Mac adds folders in the settings (Settings > Plug-ins)", kind.trim_start_matches(pn_model::plugins::OFX))
}
/// The same of one that is in the project: nobody asked to look for plug-ins.
fn here(kind: &str) -> Result<Arc<ofx::Plugin>> {
    ofx::known(kind).with_context(|| format!("{}; openfx(op=list) looks at them", none(kind)))
}
/// Before an effect, a transition or a generator of a plug-in is made: it is there, usable as that and not blocked; its table is made.
pub(crate) fn prepare(id: &str, kind: Kind) -> Result<()> {
    if !id.starts_with(pn_model::plugins::OFX) {
        return Ok(());
    }
    let any = find(id)?;
    if let Some(b) = ofx::blocked(id) {
        bail!("{} is blocked: {}; openfx(op=allow, id={}) tries it again", any.label, b.why, any.id)
    }
    if let Some(ofx::Not::Usable(w)) = ofx::seen(id, kind).not {
        bail!("{} cannot be used: {w}", any.label)
    }
    ofx::table(&*ofx::known_as(id, kind).context("plug-in")?).context("no table")?;
    Ok(())
}
/// The effect of a plug-in, its plug-in, and the moment of the playhead in it (frames of the clip, or of the timeline).
fn effect(app: &App, a: &Args) -> Result<(Arc<Sequence>, Effect, Arc<ofx::Plugin>, f64)> {
    let seq = app.seq(a)?;
    let id = a.id("fx")?;
    let p = app.project();
    let e = super::objects::find_fx(&p, &seq, id).cloned().with_context(|| format!("no effect fx:{id}"))?;
    ensure!(e.kind.starts_with(pn_model::plugins::OFX), "fx:{id} is no OpenFX plug-in ({})", e.kind);
    let plugin = here(&e.kind)?;
    let at = app.playhead(&seq);
    let clip = seq.tracks().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().any(|x| x.id == id));
    let t = clip.map_or(at, |c| at - c.start);
    Ok((seq.clone(), e, plugin, t.secs() * seq.rate.fps()))
}
/// An effect as something that its plug-in is told of.
fn told(seq: &Sequence, e: &Effect) -> hears::Told {
    let clip = seq.tracks().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().any(|x| x.id == e.id)).map_or(0, |c| c.id);
    hears::Told { seq: seq.id, target: Target::Fx(e.id), id: e.id, kind: Kind::Effect, name: e.kind.clone(), params: e.params.clone(), was: None, clip }
}
/// What an address stands for that a plug-in draws: an effect (fx:88), a generated clip (generator:12), a transition (transition:12.head).
fn drawn_by(app: &App, a: &Args) -> Result<(Arc<Sequence>, hears::Told, Arc<ofx::Plugin>, f64)> {
    let said = a.need("fx")?;
    if !said.starts_with("generator:") && !said.starts_with("transition:") {
        let (seq, e, plugin, frame) = effect(app, a)?;
        let t = told(&seq, &e);
        return Ok((seq, t, plugin, frame));
    }
    let seq = app.seq(a)?;
    let target = super::params::resolve(app, &seq, said)?;
    let t = hears::at(&seq, &target).with_context(|| format!("{said} is drawn by no OpenFX plug-in"))?;
    let plugin = ofx::known_as(&t.name, t.kind).with_context(|| none(&t.name))?;
    let at = app.playhead(&seq);
    let at = seq.clip(t.clip).map_or(at, |c| at - c.start);
    let frame = at.secs() * seq.rate.fps();
    Ok((seq, t, plugin, frame))
}
fn draws(plugin: &ofx::Plugin) -> Result<()> {
    use pn_media::ofx::Overlay;
    match plugin.overlay {
        Overlay::Draws => {}
        Overlay::None => bail!("{} draws nothing over the viewer", plugin.label),
        Overlay::OpenGl => bail!("{} draws over the viewer with OpenGL, which Pounce does not offer: its parameters are set in the inspector", plugin.label),
    }
    Ok(())
}
/// Does something with the instance of something that a plug-in draws: the one that renders, or a new one, which begins with `begin`.
#[allow(clippy::too_many_arguments)]
fn with<R>(uuid: &str, seq: &Sequence, t: &hears::Told, plugin: &Arc<ofx::Plugin>, frame: f64, begin: &ParamSet, patience: Option<std::time::Duration>, f: impl FnOnce(&mut ofx::Instance) -> Result<R>) -> Result<R> {
    if let Some(b) = ofx::blocked(&t.name) {
        bail!("{} is blocked: {}", plugin.label, b.why)
    }
    let rate = seq.rate.fps();
    let (dur, from) = t.span(seq);
    // (an effect that renders has its instance already; the space it works in is the renderer's to say)
    let guess = pn_color::ColorSpace { gamut: pn_color::Gamut::Ap1, tf: pn_color::Transfer::Linear };
    let second = t.kind == Kind::Effect && plugin.second().is_some() && !t.params.text(pn_model::plugins::SECOND).is_empty();
    let how = ofx::Opened { w: seq.width.max(1), h: seq.height.max(1), rate, frames: dur.secs() * rate, working: guess, second };
    let whose = ofx::Whose::new(uuid, t.id, t.kind, &t.name, &how);
    ofx::with(&whose, patience, || ofx::Instance::open(&*ofx::now(plugin)?, how, frame, begin), |i| {
        i.lasts((dur.secs() * rate).round(), from.secs() * rate);
        f(i)
    })
}
/// Pixels of the frame per pixel of the screen.
fn pixel(a: &Args) -> Result<f64> {
    let p = a.f64("pixel").unwrap_or(1.0);
    ensure!(p > 0.0 && p.is_finite(), "pixel is more than 0");
    Ok(p)
}
/// Sets what the plug-in set (`{"pid", "v" | "text", "frame"?}`) in the project; strokes of a person with the same `key` are one step.
fn set_changes(app: &App, a: &Args, told: &hears::Told, what: &str, changes: &[Value], key: &str, o: &mut Value) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let ((), info) = app.mutate_key(a, what, key, |p| hears::put(p, told, changes))?;
    o["set"] = json!(changes.iter().map(|c| &c["pid"]).collect::<Vec<_>>());
    o["rev"] = info["rev"].clone();
    Ok(())
}
/// What the plug-in drew, in pixels of the frame from its top left (OpenFX counts from the bottom).
fn drawn(prims: &[ofx::Prim], h: f64) -> Value {
    json!(prims.iter().map(|p| json!({"kind": p.kind, "points": p.points.iter().map(|q| [q[0], h - q[1]]).collect::<Vec<_>>(), "colour": p.colour, "width": p.width, "stipple": p.stipple, "text": p.text})).collect::<Vec<_>>())
}
/// A bundle that somebody names, as it lies in the folders whose plug-ins are used. What lies elsewhere is not looked at: that would run it.
fn named(b: &str) -> Result<std::path::PathBuf> {
    ofx::lies_here(std::path::Path::new(b)).with_context(|| {
        let dirs = ofx::folders().iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(", ");
        format!("{b} is none of the bundles in the folders of OpenFX ({dirs}). Looking at a bundle runs it, so only those are looked at; the person at this Mac adds folders in the settings (Settings > Plug-ins). Nothing was done")
    })
}
/// The folders besides the system's become these. One more is the person's word: what lies there may run from then on. One less as well: the effects of every film that
/// uses its plug-ins are gone then.
fn set_folders(app: &App, c: &Ctx, f: &Value) -> Result<()> {
    let l: Vec<std::path::PathBuf> = f.as_array().context("folders: a list of paths")?.iter().map(|x| x.as_str().map(std::path::PathBuf::from).context("folders: paths")).collect::<Result<_>>()?;
    let l: Vec<std::path::PathBuf> = l.into_iter().map(|d| if d.is_absolute() { d.canonicalize().unwrap_or(d) } else { d }).collect();
    let have = ofx::added();
    for d in &l {
        ensure!(d.is_absolute() && !d.components().any(|c| c == std::path::Component::ParentDir), "{} is no absolute path", d.display());
        ensure!(have.contains(d) || crate::doors::person(app, c), "only the person at this Mac adds a folder of plug-ins, in the settings (Settings > Plug-ins): every bundle in it is a program that may run. Nothing was changed");
    }
    let gone = have.iter().find(|d| !l.contains(d)).filter(|_| !crate::doors::person(app, c));
    if let Some(d) = gone {
        bail!("only the person at this Mac takes a folder of plug-ins away ({}), in the settings (Settings > Plug-ins): films use what lies in it. Nothing was changed", d.display())
    }
    ofx::set_folders(l);
    Ok(())
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "list" => {
            let text = a.str("text").unwrap_or("").to_lowercase();
            let l: Vec<ofx::Plugin> = all().iter().filter(|p| text.is_empty() || p.id.to_lowercase().contains(&text) || p.label.to_lowercase().contains(&text) || p.group.to_lowercase().contains(&text)).cloned().collect();
            let l = rows(&l);
            Ok(json!({"hosting": ofx::available(), "folders": ofx::folders(), "plugins": l}).into())
        }
        "look" => {
            let again = a.bool("again").unwrap_or(false);
            let bundle = match (a.str("bundle"), a.str("id")) {
                (Some(b), _) => named(b)?,
                (None, Some(id)) => find(id)?.bundle.clone(),
                _ => bail!("id or bundle is required"),
            };
            let v = ofx::probe(&bundle, again)?;
            let only = a.str("id").map(|i| i.trim_start_matches(pn_model::plugins::OFX).to_string());
            let l: Vec<Value> = v
                .iter()
                .filter(|p| only.as_ref().is_none_or(|i| *i == p.id))
                .map(|p| {
                    let mut o = plugin_json(p);
                    o["params"] = json!(p.params.iter().filter(|x| x.valued() && !x.secret).map(param_json).collect::<Vec<_>>());
                    o["contexts"] = json!(p.contexts);
                    o
                })
                .collect();
            Ok(json!({"bundle": bundle, "plugins": l}).into())
        }
        "folders" => {
            if let Some(f) = a.get("folders") {
                set_folders(app, c, f)?
            }
            Ok(json!({"folders": ofx::folders(), "added": ofx::added(), "bundles": ofx::installed(), "new": ofx::unseen()}).into())
        }
        "allow" => {
            let id = a.need("id")?;
            let short = id.trim_start_matches(pn_model::plugins::OFX);
            let theirs = ofx::blocked(id).is_some_and(|b| b.person) || ofx::state().iter().any(|(k, b)| k == short && b.person);
            ensure!(!theirs || crate::doors::person(app, c), "{short} was blocked by the person at this Mac, who alone allows it again. Nothing was changed");
            ensure!(ofx::allow(id), "{short} is not blocked");
            Ok(json!({"allowed": id}).into())
        }
        "block" => {
            let id = a.need("id")?;
            let p = here(id)?;
            ofx::block_by(&p.id, a.str("why").unwrap_or("blocked by hand"), crate::doors::person(app, c));
            ofx::drop_instances(&p.id);
            Ok(json!({"blocked": p.id}).into())
        }
        "overlay" => {
            let (seq, e, plugin, frame) = effect(app, a)?;
            draws(&plugin)?;
            let px = pixel(a)?;
            let r = with(&app.project().uuid, &seq, &told(&seq, &e), &plugin, frame, &e.params, Some(MOMENT), |i| i.draw(frame, &e.params, px));
            let o = match r {
                Ok(l) => json!({"fx": format!("fx:{}", e.id), "prims": drawn(&l, seq.height as f64)}),
                // (what lies over a picture is not waited for while the picture is made)
                Err(x) if x.is::<ofx::Busy>() => json!({"fx": format!("fx:{}", e.id), "prims": [], "busy": true}),
                Err(x) => return Err(x),
            };
            Ok(o.into())
        }
        "pen" => {
            let (seq, e, plugin, frame) = effect(app, a)?;
            let told = told(&seq, &e);
            let phase = a.need("phase")?;
            ensure!(matches!(phase, "down" | "move" | "up"), "phase is down, move or up");
            let xy: Vec<f64> = a.get("xy").and_then(Value::as_array).map(|v| v.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            ensure!(xy.len() == 2, "xy: [x, y] in pixels of the frame, from its top left");
            draws(&plugin)?;
            let px = pixel(a)?;
            let (taken, changes, prims) = with(&app.project().uuid, &seq, &told, &plugin, frame, &e.params, None, |i| i.pen(phase, [xy[0], seq.height as f64 - xy[1]], frame, &e.params, px))?;
            let mut o = json!({"fx": format!("fx:{}", e.id), "taken": taken, "prims": drawn(&prims, seq.height as f64)});
            set_changes(app, a, &told, &format!("Overlay of {}", plugin.label), &changes, &format!("ofx-pen:{}", e.id), &mut o)?;
            Ok(o.into())
        }
        "press" => {
            let (seq, t, plugin, frame) = drawn_by(app, a)?;
            let pid = a.need("param")?;
            let buttons = || plugin.params.iter().filter(|p| p.ty == ofx::abi::ParamTypePushButton).map(|p| p.pid.as_str()).collect::<Vec<_>>().join(", ");
            ensure!(plugin.param(pid).is_some_and(|p| p.ty == ofx::abi::ParamTypePushButton), "{} has no button {pid}; its buttons: {}", plugin.label, buttons());
            let changes = with(&app.project().uuid, &seq, &t, &plugin, frame, &t.params, None, |i| i.answer(Some(pid), frame, &t.params))?;
            let mut o = json!({"fx": a.need("fx")?, "pressed": pid});
            let words = plugin.param(pid).map_or(pid, |p| &p.label);
            set_changes(app, a, &t, &format!("{words} of {}", plugin.label), &changes, "", &mut o)?;
            Ok(o.into())
        }
        _ => {
            let mut o = json!({"hosting": ofx::available(), "new": ofx::unseen(), "blocked": ofx::state().iter().map(|(k, b)| json!({"id": k, "why": b.why, "bundle": b.bundle})).collect::<Vec<_>>(), "helpers": ofx::instances().iter().map(|(e, k, pid)| json!({"fx": format!("fx:{e}"), "type": k, "pid": pid})).collect::<Vec<_>>()});
            if a.get("fx").is_some() {
                let (_, e, plugin, _) = effect(app, a)?;
                o["plugin"] = plugin_json(&plugin);
                if let Some(i) = ofx::instances().iter().find(|i| i.0 == e.id && i.1 == e.kind) {
                    o["helper"] = json!(i.2)
                }
            }
            Ok(o.into())
        }
    }
}
