//! What a timeline is made with and this Mac has not, or what has no effect: measurements of stabilised clips, masks, LUTs, fonts, effects of the
//! wrong kind, keyframes outside of their clip; compounds with nothing in them, linked clips that lie out of sync. Told before anything is delivered, without decoding.
use crate::job::{Finding, Level};
use pn_base::*;
use pn_model::*;
use pn_model::{code_here, pixel_code};
use std::collections::BTreeMap;
use std::path::Path;

/// Why a file is no LUT; read once for what lies there.
fn no_lut(path: &str) -> Option<String> {
    type Read = std::collections::HashMap<String, (pn_media::Stamp, Option<String>)>;
    static READ: parking_lot::Mutex<Option<Read>> = parking_lot::Mutex::new(None);
    let stamp = pn_media::stamp(Path::new(path)).ok()?;
    if let Some(r) = READ.lock().as_ref().and_then(|r| r.get(path)).filter(|r| r.0 == stamp) {
        return r.1.clone();
    }
    let why = pn_color::Lut::load(Path::new(path)).err().map(|e| e.root_cause().to_string());
    let mut g = READ.lock();
    let r = g.get_or_insert_default();
    if r.len() >= 1000 {
        r.clear()
    }
    r.insert(path.to_string(), (stamp, why.clone()));
    why
}
/// Findings for [a, b) of a timeline and the timelines inside it. `pictures`: the picture is delivered, not only the sound.
/// `output`: the output space of the project is the one that is written.
pub fn findings(p: &Project, s: &Sequence, a: Time, b: Time, pictures: bool, output: bool) -> Vec<Finding> {
    let mut w = Walk { p, pictures, found: BTreeMap::new(), depth: 0 };
    if pictures {
        colour_ids::settings(&p.color, &mut |what, id, shown| {
            if output || what != "output colour space" {
                w.space(what, id, shown, "the project", a)
            }
        });
        if p.color.drt == "ocio" && output {
            w.ocio(None, None, &format!("the view '{}' of '{}'", p.color.ocio_view, p.color.ocio_display), a)
        }
    }
    w.timeline(s, a, b);
    w.found.into_iter().map(|((level, kind, _), (what, names, at))| {
        let n = names.len();
        let list = names.iter().take(5).cloned().collect::<Vec<_>>().join(", ") + if n > 5 { " and more" } else { "" };
        let mut f = Finding::new(kind, level, what.replace("{n}", &n.to_string()).replace("{names}", &list));
        (f.count, f.names, f.at) = (n, names.into_iter().take(10).collect(), at.into_iter().take(50).collect());
        f
    }).rev().collect()
}
/// Pictures that are made to be kept have their plug-ins, or are not made: refused with their names before anything is.
pub fn plug_ins(p: &Project, s: &Sequence, a: Time, b: Time) -> Result<()> {
    match findings(p, s, a, b, true, true).into_iter().find(|f| f.kind == "plug_in" && f.level == Level::Error) {
        Some(f) => bail!("{}", f.message),
        None => Ok(()),
    }
}
/// What stands in for something in a picture that is rendered: the fonts and colour spaces, and what is left out because this version does not know it. The renderer itself says
/// what it misses (LUTs, masks, effects of clips).
pub fn stand_ins(p: &Project, s: &Sequence, a: Time, b: Time, pictures: bool, output: bool) -> Vec<String> {
    findings(p, s, a, b, pictures, output).into_iter().filter(|f| ["font", "colour", "unknown"].contains(&f.kind)).map(|f| f.message).collect()
}
/// What is not on this Mac as the project asks for it, and is left out or has something else in its place. A job may refuse to be rendered so (`refuse_missing`).
const STAND_INS: [&str; 6] = ["lut", "font", "colour", "ocio", "network", "unknown"];
/// (of an effect, see `Walk::idle`)
const IDLE: &str = "{n} effects do not apply to what they are on: {names}; fx(op=remove)";
/// For such a job: they end it.
pub fn refuse(v: &mut [Finding]) {
    v.iter_mut().filter(|f| f.level == Level::Warning && STAND_INS.contains(&f.kind)).for_each(|f| f.level = Level::Error)
}
/// The same when it begins: what was there when it was asked for may be gone.
pub fn whole(p: &Project, s: &Sequence, a: Time, b: Time, pictures: bool, output: bool) -> Result<()> {
    let v: Vec<String> = findings(p, s, a, b, pictures, output).into_iter().filter(|f| f.level == Level::Warning && STAND_INS.contains(&f.kind)).map(|f| f.message).collect();
    ensure!(v.is_empty(), "{}", v.join("; "));
    Ok(())
}
/// By level, kind and what it is about: the message, the objects, the places.
type Found = BTreeMap<(Level, &'static str, String), (String, Vec<String>, Vec<f64>)>;
struct Walk<'a> {
    p: &'a Project,
    pictures: bool,
    found: Found,
    depth: usize,
}
impl Walk<'_> {
    fn say(&mut self, kind: &'static str, level: Level, about: &str, message: String, name: String, at: Time) {
        let (_, names, places) = self.found.entry((level, kind, about.into())).or_insert_with(|| (message, vec![], vec![]));
        if !names.contains(&name) {
            names.push(name);
            places.push(at.secs());
        }
    }
    /// Linked sound that does not lie with its picture, where that can be known.
    fn sync(&mut self, s: &Sequence, a: Time, b: Time) {
        for x in pn_model::sync::off(s) {
            let (Some(c), Some(t), Some(with)) = (s.clip(x.clip), s.track(x.on), s.find(x.with)) else { continue };
            if t.muted || !c.enabled || c.start >= b || c.end() <= a {
                continue;
            }
            let who = format!("clip:{} {} on {} is {:+} frames from clip:{} on {}", c.id, c.name, s.track_label(t.id), x.frames, with.2.id, s.track_label(with.0.id));
            self.say("sync", Level::Warning, "", "{n} linked clips lie out of sync: {names}; edit(op=move, clips, dt, linked=false) brings one back, edit(op=unlink) says that it is meant".into(), who, c.start.max(a))
        }
    }
    /// Parts of a clip that shows a timeline in which that one has nothing.
    fn compound(&mut self, s: &Sequence, c: &Clip, picture: bool, (a, b): (Time, Time)) {
        let n = |t: Time| s.rate.to_frame_round(t);
        let inside = if picture { pn_model::nested::black(self.p, s, c, s.rate) } else { pn_model::nested::empty(self.p, c, true, s.rate) };
        let inside = inside.into_iter().map(|(x, y)| (x.max(a), y.min(b)));
        let v: Vec<(Time, Time)> = inside.filter(|(x, y)| n(*y) > n(*x)).collect();
        let (frames, all) = (v.iter().map(|(x, y)| n(*y) - n(*x)).sum::<i64>(), n(c.end().min(b)) - n(c.start.max(a)));
        // sound that pauses is sound
        let Some(first) = v.first().filter(|_| frames >= all || picture) else { return };
        let what = if picture { "black" } else { "silent" };
        let of = self.p.seq(c.sequence).map_or("which is gone".to_string(), |q| format!("'{}'", q.name));
        let more = if v.len() > 1 { format!(" in {} parts", v.len()) } else { String::new() };
        let at = s.rate.timecode(n(first.0 + s.start_tc), s.drop_frame);
        let m = format!("{{names}} is {what} for {frames} of its {all} frames{more}, from {at}: timeline:{} {of} that it shows has nothing there", c.sequence);
        self.say("compound", Level::Warning, &format!("{}", c.id), m, format!("clip:{} {}", c.id, c.name).trim_end().to_string(), first.0);
    }
    /// Tracks that duck under nothing.
    fn ducking(&mut self, s: &Sequence, a: Time) {
        use pn_model::duck::{Why, fault, fault_of};
        let tracks = s.audio.iter().filter(|t| !t.muted && t.clips.iter().any(|c| c.enabled)).map(|t| (t.id, s.track_label(t.id), "track", fault(s, t)));
        // (a bus with something on its way to it)
        let fed = |b: Id| s.feeds().any(|(_, f)| f.goes_to(b));
        let buses = s.buses.iter().filter(|b| !b.muted && fed(b.id)).map(|b| (b.id, s.bus_label(b.id), "bus", fault_of(s, b.id, &b.audio)));
        // gates and compressors whose key is not there
        let t = s.audio.iter().filter(|t| !t.muted && t.clips.iter().any(|c| c.enabled)).map(|t| (t.id, s.track_label(t.id), "track", &t.audio));
        let b = s.buses.iter().filter(|b| !b.muted && fed(b.id)).map(|b| (b.id, s.bus_label(b.id), "bus", &b.audio));
        for (id, label, kind, p) in t.chain(b).collect::<Vec<_>>() {
            for (k, w) in pn_model::duck::key_faults(s, id, p) {
                let gate = k == pn_model::duck::GATE_KEY;
                let (what, so) = if gate { ("gate", "stays shut") } else { ("compressor", "does nothing") };
                let w = match w {
                    Why::Muted(of) => format!("its key {} is muted", s.track_label(of)),
                    Why::Gone(of) => format!("its key track:{of} is not there any more"),
                    _ => continue,
                };
                let help = format!("{{n}} {what}s listen to nothing and {so}: {{names}}; param_set(target={kind}:{label}, values={{\"{k}\":\"own\"}}) lets one listen to its own sound");
                self.say("sidechain", Level::Warning, what, help, format!("{label} of '{}' ({w})", s.name), a)
            }
        }
        for (id, label, kind, why) in tracks.chain(buses).collect::<Vec<_>>() {
            let at = format!("{kind}:{label}");
            let Some(why) = why else { continue };
            let why = match why {
                Why::None => "no source was chosen".to_string(),
                Why::Gone(of) => format!("its source track:{of} is not there any more"),
                Why::Itself => "it is its own source".into(),
                Why::Muted(of) => format!("its source {} is muted", s.track_label(of)),
            };
            // (of several the first is the example)
            let other = s.audio.iter().find(|x| x.id != id && !x.muted).map_or("A2".into(), |x| s.track_label(x.id));
            let help = format!("{{n}} tracks duck under nothing: {{names}}; param_set(target={at}, values={{\"duck_source\":\"{other}\"}}) names the track to listen to, duck_on=false ends it");
            let who = format!("{label} of '{}' ({why})", s.name);
            self.say("ducking", Level::Warning, "", help, who, a)
        }
    }
    /// An effect on something that it does nothing for, or one that this version has never heard of: it came with a project of a newer one.
    fn idle(&mut self, kind: &str, about: &str, message: &str, name: String, at: Time) {
        if kind == "comp" || plugins::hosted(kind) || schemas::video_fx(kind).is_some() || schemas::audio_fx(kind).is_some() {
            return self.say("effect", Level::Warning, about, message.into(), name, at);
        }
        self.unknown(name, at)
    }
    fn unknown(&mut self, name: String, at: Time) {
        self.say("unknown", Level::Warning, "", "{n} effects are not known to this version of Pounce, what they do is left out: {names}; a newer version knows them".into(), name, at)
    }
    /// Effects of a track, a timeline or a grade group.
    fn picture_fx(&mut self, l: &[Effect], who: &str, at: Time) {
        for e in l.iter().filter(|e| e.enabled) {
            colour_ids::params(&e.params, &mut |what, id, shown| self.space(what, id, shown, who, at));
            if e.kind == "lut" {
                self.lut(e.params.text("path"), who, at)
            }
            self.network(pn_render::networks::asked(&e.kind, &e.params), who, at);
            self.ocio(Some(&e.kind), Some(&e.params), who, at);
            if self.plug(&e.kind, &format!("fx:{} on {who}", e.id), at) {
                continue;
            }
            if schemas::video_fx(&e.kind).is_none() {
                self.idle(&e.kind, "clip", IDLE, format!("fx:{} {} on {who}", e.id, e.kind), at)
            }
        }
    }
    /// A plug-in of pictures, and whether it is one: one that is not drawn is told of.
    fn plug(&mut self, kind: &str, who: &str, at: Time) -> bool {
        let kind = kind.strip_prefix("fx.").or(kind.strip_prefix("gen.")).unwrap_or(kind);
        if let Some(name) = kind.strip_prefix(plugins::OFX) {
            self.openfx(kind, name, who, at);
            return true;
        }
        let Some(name) = kind.strip_prefix(plug::PLUG) else { return false };
        let why = match plug::find(kind) {
            None => "is not on this Mac".to_string(),
            Some(p) => match p.why() {
                Some(w) => w.into(),
                None => return true,
            },
        };
        let help = if why.contains("not on this Mac") { "fx(op=install, path) brings it" } else { "Pounce > Plug-ins, or fx(op=review), is where the person reviews it" };
        self.say("plug_in", Level::Error, kind, format!("the plug-in {name} {why}, {{n}} pictures are shown without it: {{names}}; {help}"), who.into(), at);
        true
    }
    /// An OpenFX plug-in that is blocked, cannot be used or is not here: nothing is rendered without it.
    fn openfx(&mut self, kind: &str, name: &str, who: &str, at: Time) {
        use pn_media::ofx::{Not, known, looked_at, seen};
        let (why, help) = match seen(kind, known(kind).map_or(plug::Kind::Effect, |p| p.kind)).not {
            None => return,
            Some(Not::Allowed(w)) => (format!("is blocked: {w}"), format!("openfx(op=allow, id={name}) tries it again")),
            Some(Not::Usable(w)) => (format!("cannot be used: {w}"), "replace or disable what uses it".into()),
            Some(Not::Here) if looked_at() => ("is not on this Mac".into(), "install it, replace it or disable what uses it".to_string()),
            // (it may lie in a bundle that nobody has looked at)
            Some(Not::Here) => ("was not looked at yet".into(), "openfx(op=list) looks at the folders".into()),
        };
        self.say("plug_in", Level::Error, kind, format!("the plug-in {name} {why}; {{n}} pictures are not rendered without it: {{names}}; {help}"), who.into(), at)
    }
    fn timeline(&mut self, s: &Sequence, a: Time, b: Time) {
        self.ducking(s, a);
        if self.depth == 0 {
            self.sync(s, a, b)
        }
        self.responses(&s.master_fx, &format!("the main output of '{}'", s.name), a);
        if self.pictures {
            self.picture_fx(&s.fx, &format!("timeline '{}'", s.name), a);
            for t in s.video.iter().filter(|t| !t.muted) {
                self.picture_fx(&t.fx, &format!("{} of '{}'", s.track_label(t.id), s.name), a)
            }
        }
        for x in s.buses.iter().filter(|x| !x.muted) {
            self.responses(&x.afx, &format!("{} of '{}'", s.bus_label(x.id), s.name), a)
        }
        for t in s.tracks().filter(|t| !t.muted) {
            let picture = t.kind != TrackKind::Audio;
            self.responses(&t.afx, &format!("{} of '{}'", s.track_label(t.id), s.name), a);
            for c in t.clips.iter().filter(|c| c.enabled && c.start < b && c.end() > a) {
                self.clip(s, t, c, picture, c.start.max(a));
                self.responses(&c.afx, &format!("clip:{} on {}", c.id, s.track_label(t.id)), c.start.max(a));
                if !picture {
                    self.speed(s, c, a, b)
                }
                if self.depth == 0 && c.is_nested() && (self.pictures || !picture) {
                    self.compound(s, c, picture, (a, b))
                }
                if let Some(q) = self.p.seq(c.sequence).filter(|q| c.sequence != 0 && q.id != s.id && self.depth < MAX_NESTING).cloned() {
                    self.depth += 1;
                    self.timeline(&q, Time::ZERO, q.duration());
                    self.depth -= 1;
                }
            }
            for e in t.afx.iter().filter(|e| e.enabled && schemas::audio_fx(&e.kind).is_none()) {
                self.idle(&e.kind, "track", "{n} effects on tracks have no effect on sound: {names}; fx(op=remove)", format!("fx:{} {}", e.id, e.kind), a);
            }
        }
        if self.pictures {
            for g in s.grade.iter() {
                self.grade(g, format!("timeline:{}", s.id), a)
            }
        }
    }
    /// A network that somebody gave and that is not on this Mac.
    fn network(&mut self, asks: Option<pn_vision::nets::For>, who: &str, at: Time) {
        // (of the age of faces and of styles Pounce has none of its own: what it does without one, and what helps)
        if let Some((f, why)) = asks.filter(|f| !f.has_own()).and_then(|f| Some((f, pn_render::networks::instead(self.p, f)?))) {
            return self.say("network", Level::Warning, f.id(), format!("{why}; in {{n}} places: {{names}}"), who.into(), at);
        }
        let Some((f, n)) = asks.and_then(|f| Some((f, self.p.networks.get(f.id())?))) else { return };
        if pn_render::networks::instead(self.p, f).is_some() {
            self.say("network", Level::Warning, f.id(), format!("the network {} is not on this Mac or cannot be used, Pounce's own stands in for it in {{n}} places: {{names}}; model(op=install, path=its package) brings it, model(op=use, id={}) leaves it", n.name, pn_vision::nets::own_id(f)), who.into(), at)
        }
    }
    fn space(&mut self, what: &str, id: &str, shown: &str, who: &str, at: Time) {
        let stands = if shown.is_empty() { "it has no effect".into() } else { format!("{shown} stands in for it") };
        self.say("colour", Level::Warning, &format!("{what} {id}"), format!("the {what} '{id}' of {{names}} is unknown here, {stands}"), who.into(), at)
    }
    fn lut(&mut self, path: &str, who: &str, at: Time) {
        if path.is_empty() || path.starts_with("builtin:") {
            return;
        }
        let Some(what) = lut_fault(path) else {
            if crate::luts::changed(self.p, path) {
                self.say("lut", Level::Warning, path, format!("the LUT {path} holds something else now than when it was chosen, and {{n}} clips or grades are shown with what it holds now: {{names}}. Look at them; choose it again where it is used, or put the old file back"), who.into(), at)
            }
            return;
        };
        self.say("lut", Level::Warning, path, format!("the LUT {path} {what}, {{n}} clips or grades are shown without it: {{names}}; lut(op=import) or choose another one"), who.into(), at)
    }
    /// The OpenColorIO configuration of the project, for its rendering, or for an effect of that kind: that it is here, and that it has what is asked of it.
    fn ocio(&mut self, effect: Option<&str>, params: Option<&ParamSet>, who: &str, at: Time) {
        if effect.is_some_and(|k| !matches!(k, "ocio" | "fx.ocio")) {
            return;
        }
        let so = if effect.is_some() { "shown without it" } else { "rendered by Pounce" };
        let Err(e) = pn_render::ocio::config(&self.p.color.ocio).map(|c| self.read_otherwise(&c, who, at)) else {
            let of = match params {
                Some(p) => pn_render::ocio::effect_fault(&self.p.color.ocio, p),
                None => pn_render::ocio::view_fault(&self.p.color),
            };
            if let Some(e) = of {
                let help = if effect.is_some() { "param_set chooses another one" } else { "color_manage(op=ocio, display=..., view=..., looks=...) chooses another one" };
                self.say("ocio", Level::Warning, &e.clone(), format!("{e}: pictures are {so} ({{n}}): {{names}}; {help}"), who.into(), at)
            }
            return;
        };
        self.say("ocio", Level::Warning, so, format!("{e:#}: pictures are {so} ({{n}}): {{names}}; color_manage(op=ocio, config=...) names where it is"), who.into(), at)
    }
    /// A configuration with a search path whose files are read from it alone now, where Pounce read a file of the same name beside the configuration
    /// before: pictures of a project of before may look otherwise. Said once for the configuration.
    fn read_otherwise(&mut self, c: &pn_color::ocio::Config, who: &str, at: Time) {
        let moved = c.moved_by_search_path();
        if moved.is_empty() {
            return;
        }
        let each: Vec<String> = moved.iter().take(6).map(|(n, now, was)| format!("{n} from {} (before: {})", now.display(), was.display())).collect();
        let more = if moved.len() > 6 { format!(" and {} more", moved.len() - 6) } else { String::new() };
        let about = format!("{} search path", self.p.color.ocio);
        let text = format!("the OpenColorIO configuration {} reads its files from its search path alone, as OpenColorIO does, where Pounce read the file beside it first before: {}{more}; pictures made before may look otherwise ({{n}}): {{names}}", self.p.color.ocio, each.join(", "));
        self.say("ocio", Level::Warning, &about, text, who.into(), at)
    }
    /// Impulse responses that are not there.
    fn responses(&mut self, fx: &[Effect], who: &str, at: Time) {
        for e in fx.iter().filter(|e| e.enabled && e.kind == pn_audio::ir::KIND) {
            let path = e.params.text("ir");
            if !path.is_empty() && !Path::new(path).is_file() {
                self.say("impulse_response", Level::Error, path, format!("the impulse response {path} is not there, {{n}} convolutions cannot be rendered: {{names}}; param_set(target=fx:{}, values={{\"ir\": …}}) names another one, fx(op=disable) leaves it out", e.id), who.into(), at)
            }
        }
    }
    fn grade(&mut self, g: &Grade, who: String, at: Time) {
        self.lut(&g.pipeline.lut, &who, at);
        self.lut(&g.pipeline.look, &who, at);
        colour_ids::grade(g, &mut |what, id, shown| self.space(what, id, shown, &who, at));
        for n in pn_model::edit::compound::on(g) {
            self.lut(&n.lut, &who, at);
            self.network(pn_render::networks::by_node(n).or_else(|| pn_render::networks::asked(&n.fx, &n.params)), &who, at);
            if n.fx == "lut" {
                self.lut(n.params.text("path"), &who, at)
            }
            self.ocio(Some(&n.fx), Some(&n.params), &format!("{who} node {}", n.id), at);
            if !n.fx.is_empty() && !self.plug(&n.fx, &format!("{who} node {}", n.id), at) && schemas::video_fx(&n.fx).is_none() {
                self.idle(&n.fx, "node", "{n} grade nodes have an effect that is none of a picture: {names}", format!("{who} node {} ({})", n.id, n.fx), at)
            }
        }
    }
    /// Nodes of a composition: kinds that are not known, LUTs, fonts, loaders that show nothing.
    fn comp(&mut self, g: &comp::Comp, who: &str, at: Time) {
        for n in g.all_nodes().into_iter().filter(|n| n.enabled) {
            let name = format!("comp:{}/{} ({who})", g.id, n.id);
            self.lut(&n.lut, &name, at);
            self.network(pn_render::networks::asked(&n.kind, &n.params), &name, at);
            if n.kind == "fx.lut" {
                self.lut(n.params.text("path"), &name, at)
            }
            let model = n.params.text("path");
            if n.kind == "3d.model" && !model.is_empty() && !Path::new(model).is_file() {
                self.say("model", Level::Error, model, format!("the file of things in space {model} is not there, {{n}} nodes show nothing: {{names}}; param_set(target=comp:{}/{}, values={{\"path\": …}}) names another one", g.id, n.id), name.clone(), at)
            }
            self.ocio(Some(&n.kind), Some(&n.params), &name, at);
            // (a program from elsewhere that nobody reviewed here is not compiled)
            let code = n.params.text(pixel_code::CODE);
            if n.kind == "custom" && !code.trim().is_empty() && pixel_code::program(code).is_ok()
                && let Err(w) = code_here::may_compile(code)
            {
                let help = if w == code_here::Not::Unreviewed { "; the person reviews it in the Inspector of the node, or with comp(op=review, comp, node)" } else { "" };
                self.say("code", Level::Error, "comp", format!("{{n}} custom nodes of compositions hand their first picture on, their programs {}: {{names}}{help}", w.words().split(':').next().unwrap_or_default()), name.clone(), at)
            }
            if !self.plug(&n.kind, &name, at) && n.info().is_none() {
                self.unknown(format!("{} of {name}", n.kind), at)
            }
            let gone = match n.kind.as_str() {
                "media" => self.p.media.get(&n.media).is_none_or(|m| m.offline),
                "timeline" => self.p.seq(n.sequence).is_none(),
                _ => false,
            };
            if gone && !n.drop_zone {
                self.say("loader", Level::Error, "comp", "{n} loaders of compositions have nothing to show: {names}".into(), name.clone(), at)
            }
            let fonts = [n.params.text("font")].into_iter().chain(n.runs.iter().map(|r| r.font.as_str()));
            for f in fonts.filter(|f| !known_font(f)).map(str::to_string).collect::<Vec<_>>() {
                self.say("font", Level::Warning, &f, format!("the font '{f}' is not installed, another one stands in for it in {{n}} titles: {{names}}"), name.clone(), at)
            }
        }
    }
    /// Sound that is not heard by its speed.
    fn speed(&mut self, s: &Sequence, c: &Clip, a: Time, b: Time) {
        if !crate::unheard::has_sound(self.p, c) {
            return;
        }
        for x in pn_audio::heard::parts(c, s.rate).into_iter().filter(|x| x.from < b && x.to > a) {
            let how = if x.silent { "silent" } else { "quieter" };
            let keep = if x.instead.is_some() { "; preserve_pitch=false keeps it, as much higher or lower" } else { "" };
            let limit = if x.speed > 1.0 { "above 16 times its speed no sound is followed" } else { "below a fiftieth of its speed it stands" };
            let who = format!("clip:{} {} ({})", c.id, c.name, crate::unheard::part(s, c, &x));
            self.say("speed", Level::Warning, &format!("{how} {}", x.speed > 1.0), format!("the sound of {{n}} clips is {how} by their speed ({limit}): {{names}}{keep}"), who, x.from.max(a))
        }
    }
    fn clip(&mut self, s: &Sequence, t: &Track, c: &Clip, picture: bool, at: Time) {
        let who = format!("clip:{} {}", c.id, c.name).trim_end().to_string();
        let read = self.p.read_by(c).filter(|_| c.kind == ClipKind::Media);
        let m = read.as_ref();
        if picture && self.pictures {
            if let (Some(set), Some(m)) = (&c.stabilization, m.filter(|m| !m.info.is_still())) {
                if !pn_render::steady::place(set, m, c.stream).is_file() {
                    self.say("stabilisation", Level::Error, "", "{n} stabilised clips are shown as they were shot, their measurement is not on this Mac: {names}; stabilize(op=analyze, clips=...) makes it again".into(), who.clone(), at)
                }
            }
            let resolved = self.p.resolve_pipeline(c.grade.as_deref(), m.map(|m| &**m));
            if let Some(m) = m {
                colour_ids::media(m, &mut |what, id, shown| self.space(what, id, shown, &format!("media:{} {}", m.id, m.name), at));
                colour_ids::pipeline(&resolved, &mut |what, id, shown| self.space(what, id, shown, &who, at));
            }
            for e in c.fx.iter().filter(|e| e.enabled) {
                colour_ids::params(&e.params, &mut |what, id, shown| self.space(what, id, shown, &who, at));
                if e.kind == "lut" {
                    self.lut(e.params.text("path"), &who, at)
                }
                self.network(pn_render::networks::asked(&e.kind, &e.params), &who, at);
                self.ocio(Some(&e.kind), Some(&e.params), &who, at)
            }
            if let Some(g) = self.p.groups.iter().find(|g| c.group != 0 && g.id == c.group) {
                let (fx, name) = (g.fx.clone(), format!("grade group '{}'", g.name));
                self.picture_fx(&fx, &name, at)
            }
            self.lut(&resolved.lut, &who, at);
            self.lut(&resolved.look, &who, at);
            let groups = self.p.groups.iter().filter(|g| c.group != 0 && g.id == c.group).flat_map(|g| g.pre.iter().chain(&g.post));
            let grades: Vec<&std::sync::Arc<Grade>> = c.grade.iter().chain(groups).collect();
            for g in grades {
                self.grade(g, who.clone(), at);
                let Some(m) = m else { continue };
                for w in pn_model::edit::compound::on(g).flat_map(|n| &n.windows).filter(|w| w.kind == WindowType::Matte && !w.disabled) {
                    let Some(o) = &w.outline else { continue };
                    if masks(m, c, o).iter().any(|f| !f.is_file()) {
                        self.say("mask", Level::Error, "", "the masks of {n} windows are not on this Mac, the windows cover nothing: {names}; mask(op=make, clip=...) makes them again".into(), format!("window:{} of {who}", w.id), at)
                    }
                }
            }
            // external mattes that end before their clip, or begin later
            for (node, matte, frames, first) in pn_model::mattes::beyond(self.p, s.rate, c) {
                let name = self.p.media.get(&matte).map_or(String::new(), |m| m.name.clone());
                let at = s.rate.timecode(s.rate.to_frame(first + s.start_tc), s.drop_frame);
                self.say("matte", Level::Warning, "", "{n} nodes have no picture of their external matte in parts of their clips, their keys are empty there: {names}; media_set(values.mattes: offset) or a shorter clip".into(), format!("{who} node {node}: '{name}' has none for {frames} frames from {at}"), first);
            }
            for o in m.iter().flat_map(|_| pn_render::mattes::wanted(self.p, c)) {
                let Some(m) = m else { continue };
                if masks(m, c, &o).iter().all(|f| f.is_file()) {
                    continue;
                }
                let (what, text) = match o.of {
                    OutlineOf::Depth => ("depth", "how near things are has not been guessed in {n} clips, their effects that go by it do nothing: {names}; mask(op=make, clip=...) guesses it"),
                    OutlineOf::Sky => ("sky", "the sky has not been found in {n} clips, their effects that go by it do nothing: {names}; mask(op=make, clip=...) finds it"),
                    OutlineOf::Faces => ("faces", "faces have not been found in {n} clips, their effects that go by them do nothing: {names}; mask(op=make, clip=...) finds them"),
                    OutlineOf::Surface => ("surface", "surfaces have not been followed in {n} clips, their graphics are not there: {names}; mask(op=make, clip=...) follows them"),
                    _ => ("subjects", "people and things have not been found in {n} clips, their effects that go by them do nothing: {names}; mask(op=make, clip=...) finds them"),
                };
                self.say("mask", Level::Error, what, text.into(), who.clone(), at)
            }
            if let Some(t) = pn_render::fx::without_good(self.p, s, c) {
                self.say("repair", Level::Warning, "", "{n} clips have frames replaced and no good one near to make them from, they are shown as they are: {names}; fx(op=repair, target=..., at=..., erase=true) leaves them as they were".into(), who.clone(), at.max(t))
            }
            if c.kind == ClipKind::Title {
                let font = pn_render::titles::params(s, c).text("font").to_string();
                if !known_font(&font) {
                    self.say("font", Level::Warning, &font, format!("the font '{font}' is not installed, another one stands in for it in {{n}} titles: {{names}}"), who.clone(), at)
                }
                for f in c.runs.iter().map(|r| r.image.as_str()).filter(|f| !f.is_empty() && !std::path::Path::new(f).is_file()) {
                    self.say("picture", Level::Error, f, format!("the picture {f} is not there, a frame stands for it in {{n}} titles: {{names}}"), who.clone(), at)
                }
                for f in c.runs.iter().map(|r| r.font.as_str()).filter(|f| !known_font(f)) {
                    self.say("font", Level::Warning, f, format!("the font '{f}' is not installed, another one stands in for it in {{n}} titles: {{names}}"), who.clone(), at)
                }
            }
        }
        if picture && self.pictures {
            let own = crate::carry::fonts::given(c);
            for g in crate::carry::needs::comps_of(self.p, c).into_iter().filter_map(|g| self.p.comp(g)) {
                // (as the clip has it)
                let mut seen = false;
                for x in own.iter().filter(|x| x.0 == g.id) {
                    seen = true;
                    self.comp(&crate::carry::fonts::drawn(g, Some(x.1)), &who, at)
                }
                if !seen {
                    self.comp(&crate::carry::fonts::drawn(g, None), &who, at)
                }
            }
        }
        if picture && self.pictures {
            for e in c.fx.iter().filter(|e| e.enabled) {
                self.plug(&e.kind, &format!("fx:{} on {who}", e.id), at);
            }
            if c.kind == ClipKind::Generator {
                if !self.plug(&c.generator, &who, at) && !c.generator.is_empty() && schemas::generator(&c.generator).is_none() {
                    self.unknown(format!("{} of {who}", c.generator), at)
                }
            }
            for x in c.head.iter().chain(&c.tail).filter(|x| !x.off) {
                if !self.plug(&x.kind, &format!("transition of {who}"), at) && x.kind != pn_model::transition::COMP && schemas::transition(&x.kind).is_none() {
                    self.unknown(format!("the transition {} of {who}", x.kind), at)
                }
            }
        }
        for e in c.fx.iter().filter(|e| e.enabled && (!picture || e.kind != "comp" && !e.kind.starts_with(plug::PLUG) && !e.kind.starts_with(plugins::OFX) && schemas::video_fx(&e.kind).is_none())) {
            self.idle(&e.kind, "clip", IDLE, format!("fx:{} {} on {who}", e.id, e.kind), at)
        }
        for e in c.afx.iter().filter(|e| e.enabled && (picture || schemas::audio_fx(&e.kind).is_none())) {
            self.idle(&e.kind, "clip", IDLE, format!("fx:{} {} on {who}", e.id, e.kind), at)
        }
        // animation that the clip never shows
        let (from, to) = (c.key_origin, c.key_origin + c.dur);
        let sets = [&c.video, &c.audio, &c.gen_params].into_iter().chain(c.fx.iter().chain(&c.afx).map(|e| &e.params));
        for v in sets.flat_map(|x| x.iter()) {
            let keys: Vec<Time> = v.keys.iter().flat_map(|k| k.iter()).filter(|k| !k.off).map(|k| k.t).collect();
            let out = keys.iter().filter(|t| **t < from || **t > to).count();
            let again = v.around.after != Again::Stay && keys.iter().all(|t| *t < from) || v.around.before != Again::Stay && keys.iter().all(|t| *t > to);
            if out > 0 && out == keys.len() && keys.len() > 1 && !again {
                self.say("keys", Level::Warning, "all", "{n} animations lie wholly outside of their clip and do not move: {names}".into(), format!("{} of {who} on {}", v.id, s.track_label(t.id)), at)
            }
        }
    }
}
/// Why a LUT has no effect, in words that follow on its name. None: it is there.
pub fn lut_fault(path: &str) -> Option<String> {
    if path.is_empty() || path.starts_with("builtin:") {
        return None;
    }
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() => no_lut(path).map(|why| format!("cannot be read ({why})")),
        Ok(_) => Some("is no file".into()),
        Err(_) => Some("is not there".into()),
    }
}
/// Files with the masks that a clip needs for an outline.
fn masks(m: &MediaItem, c: &Clip, o: &Outline) -> Vec<std::path::PathBuf> {
    let r = m.info.video.get(c.stream as usize).or(m.info.video.first()).map(|v| v.rate).unwrap_or_default();
    let (lo, hi) = c.source_range();
    let (first, last) = (r.to_frame(lo), r.to_frame((hi - Time(1)).max(lo)));
    o.in_photo(m.id).map_or(vec![], |o| pn_render::mask_files(m.pictured(), c.stream, &o, first, last))
}
/// Empty = automatic. Families are known by their name, their name in the language of the system, and "Family Weight".
pub fn known_font(name: &str) -> bool {
    if name.trim().is_empty() {
        return true;
    }
    pn_render::text_ffi::Face::resolve(name, 400, false, 12.0).1
}
