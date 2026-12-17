//! What a learnt control is for. One rule, for every way into it: devices (HID, MIDI, OSC), whoever teaches them (the person, an agent, a script), and what
//! earlier versions kept (docs/design/ui-spec.md, G-05a).
//!
//! **A control that was taught a value is the slider of that value in the Inspector.** It changes what that slider would change if it were pulled now, by as much,
//! and nothing where there is no such slider.
//!
//! 1. *Which thing.* The one whose value the Inspector (on the Photo page: the column of the photo) shows under that name, and all that are chosen with it, as the
//!    slider does (G-05, G-50). A section that is folded, another tab and what is scrolled away count: the slider is there. A value of sound of a recording is that
//!    of the clip that carries its sound. Where there is no such slider nothing is changed, and it is said why; nothing else is looked for.
//! 2. *The mixer.* A track, a bus, the main output, what they send, a fader group and the effects on them stay what they are, by their names, on every page of
//!    film. Photos have none of it (G-14).
//! 3. *How long.* From the first movement until the control rests (`REST`) or is let go it is for the same thing, whatever is chosen or played meanwhile. What is let
//!    go is heard, whatever is looked at by then.
//! 4. *A control that says a place*, and not a step, takes hold of a value where it passes it. Until then it changes nothing and it is said where the value is. The
//!    value that it was taught on it has already. (By command with `mode=absolute`, and from a program by OSC, the place is the value.)
//! 5. *What can be taught.* Every number, switch and list that has a slider, a switch or a list there; of a value with several numbers the one that was pressed, of a wheel its
//!    master. A text, what is chosen by its name (a font, a file, a look, a track), a colour, a curve and what is no value of a clip, a photo or the mixer are refused when they
//!    are taught.
//! 6. *Out of sight.* What changes where its value is not seen is named, and so is what could not be changed.
//! 7. *One thing by its number* (`node:12/3.exposure`) is meant by whoever writes it so by command: that one alone, always.
//!
//! The names: `looked_at` makes one of an address, `addresses` says what it means where no window is open; the window finds the row itself (`Hand::slider`).
use crate::tools::objects as own;
use crate::tools::params::{self, Target};
use crate::*;
use pn_model::spoken::Spoken;

// ------------------------------------------------------------------ names
/// The beginnings of the names of values of what is looked at, and an address of that form. Beside these `fx:KIND.x` is the effect of that kind, `fx:KIND#2.x` the
/// second one.
const LOOKED: [(&str, &str); 9] = [
    ("selected.", "clip:1."),
    // what a picture and its sound both have: fades, pitch
    ("sound.", "clip:1."),
    ("node.", "node:1/1."),
    ("title.", "title:1."),
    ("generator.", "generator:1."),
    ("window.", "window:1."),
    // (transition.tail.x: the one at that end, where a clip is looked at and not the transition)
    ("transition.", "transition:1.head."),
    ("comp.", "comp:1/1."),
    // a value of `photo op=edit`
    ("photo.", "clip:1."),
];
/// Own values of a clip that its sound has of its own.
const OF_BOTH: [&str; 2] = ["fade_in", "fade_out"];
/// Own values of a clip that only sound has.
const OF_SOUND: [&str; 2] = ["channel_mode", "channel_order"];
/// Rows of the Photo page that show a parameter of the clip: what they change is a value of `photo op=edit` (a photo that is turned keeps its crop inside).
const OF_PHOTOS: [(&str, &str); 5] = [("rotation", "straighten"), ("pitch", "vertical"), ("yaw", "horizontal"), ("distort", "distortion"), ("distort_edge", "edge_distortion")];
/// The name of a value of what is looked at, whatever that is: not of the mixer, and not of one thing by its number.
pub fn is_looked(name: &str) -> bool {
    fx_kind(name).is_some() || LOOKED.iter().any(|(w, _)| name.starts_with(w))
}
/// A value of a strip of the mixer, or of an effect on a track or on the whole timeline.
pub fn is_strip(name: &str) -> bool {
    ["track:", "bus:", "send:", "group:", "strip:", "master.", "master:", "timeline.fx:"].iter().any(|k| name.starts_with(k))
}
/// "gain[0]" → ("gain", Some(0)).
pub fn part(p: &str) -> (&str, Option<usize>) {
    p.split_once('[').map_or((p, None), |(p, i)| (p, i.trim_end_matches(']').parse().ok()))
}
/// `fx:gaussian_blur#2.radius` → (gaussian_blur, 2, radius). An effect by its number is that one.
fn fx_kind(a: &str) -> Option<(&str, usize, &str)> {
    // (the kinds of plug-ins have points)
    let (k, p) = a.strip_prefix("fx:")?.rsplit_once('.')?;
    let (k, n) = match k.rsplit_once('#') {
        Some((k, n)) => (k, n.parse().ok().filter(|n| *n >= 1)?),
        None => (k, 1),
    };
    (!k.is_empty() && !k.bytes().all(|b| b.is_ascii_digit())).then_some((k, n, p))
}
/// `track:A1.fx:compressor.threshold`, `master.fx:limiter.ceiling` → (track:A1, fx:compressor.threshold); `track:A1.send:B1.level` → (track:A1, send:B1.level).
fn on_strip(a: &str) -> Option<(&str, &str)> {
    let i = a.find(".fx:").or_else(|| a.find(".send:")).filter(|i| *i > 0)?;
    is_strip(a).then(|| (&a[..i], &a[i + 1..]))
}
/// `selected.x` and the like as an address that the commands could read, for a look at its form.
pub(super) fn plain(a: &str) -> String {
    if let Some((_, r)) = on_strip(a) {
        return format!("{}:1.{}", if r.starts_with("fx:") { "fx" } else { "send" }, r.rsplit_once('.').map_or("", |x| x.1));
    }
    if let Some((_, _, p)) = fx_kind(a) {
        return format!("fx:1.{p}");
    }
    for (w, b) in LOOKED {
        if let Some(r) = a.strip_prefix(w) {
            return format!("{b}{r}");
        }
    }
    if let Some((_, p)) = a.strip_prefix("strip:").and_then(|r| r.split_once('.')) {
        return format!("track:A1.{p}");
    }
    a.into()
}
/// The name that a control is taught for the value at this address: that value of what is looked at, which also means something in the next project (these controls are the
/// Mac's), or of the strip of that name. `seq`: where the thing is; without it (a file that comes from elsewhere, what 0.19 and before kept) a clip is taken as it is
/// written, and an effect stays the one that it is.
pub fn looked_at(seq: Option<&Sequence>, a: &str) -> String {
    if is_looked(a) {
        return a.into();
    }
    // (a row of the Photo page that is no parameter of one thing)
    if let Some(v) = a.strip_prefix("ui:photo/") {
        return format!("photo.{v}");
    }
    let Some((k, rest)) = a.split_once(':') else { return a.into() };
    let Some((id, p)) = rest.split_once('.').filter(|x| !x.1.is_empty()) else { return a.into() };
    let number = id.parse::<Id>().ok();
    let word = match k {
        "clip" => match p.split_once('.') {
            // (clip:12.head.transition.x is the long form of transition:12.head.x)
            Some(("head" | "tail", r)) if r.starts_with("transition.") => return format!("transition.{}", &r["transition.".len()..]),
            _ => {
                let (name, at) = part(p);
                let sound = number.zip(seq).and_then(|(i, q)| q.find(i)).is_some_and(|f| f.0.kind == TrackKind::Audio);
                if let Some(x) = OF_PHOTOS.iter().find(|x| x.0 == name).filter(|_| at.is_none() && number.zip(seq).is_some_and(|(i, q)| q.album && q.clip(i).is_some())) {
                    return format!("photo.{}", x.1);
                }
                if sound && of_both(name) { "sound" } else { "selected" }
            }
        },
        "node" | "comp" if !id.contains('/') => return a.into(),
        "node" => {
            // (on the Photo page a colour of the mixer is a value of its own: what is denser there is darker)
            let photo = seq.is_some_and(|q| q.album).then(|| crate::tools::photo_values::all().find(|v| { let (n, i) = part(p); crate::tools::photo_values::place(v).is_some_and(|x| (x.0, Some(x.1)) == (n, i)) })).flatten();
            match photo {
                Some(v) => return format!("photo.{v}"),
                None => k,
            }
        }
        "title" | "generator" | "comp" => k,
        "window" | "mask" => "window",
        "transition" => {
            return match p.split_once('.') {
                Some(("head" | "tail", r)) => format!("transition.{r}"),
                _ => a.into(),
            }
        }
        "fx" => {
            let Some((i, q)) = number.zip(seq) else { return a.into() };
            if let Some((kind, n)) = q.tracks().flat_map(|t| &t.clips).find_map(|c| nth(c.fx.iter().chain(&c.afx), i)) {
                return if n == 1 { format!("fx:{kind}.{p}") } else { format!("fx:{kind}#{n}.{p}") };
            }
            let Some((strip, kind, n)) = strips_with(q).find_map(|(s, fx)| nth(fx.iter(), i).map(|(k, n)| (s, k, n))) else { return a.into() };
            return if n == 1 { format!("{strip}.fx:{kind}.{p}") } else { format!("{strip}.fx:{kind}#{n}.{p}") };
        }
        // (by its name on the timeline, which the next one has too)
        "track" => {
            let l = number.zip(seq).filter(|(i, q)| q.track(*i).is_some()).map(|(i, q)| q.track_label(i));
            return l.map_or_else(|| a.into(), |l| format!("track:{l}.{p}"));
        }
        "bus" => {
            let l = number.zip(seq).filter(|(i, q)| q.bus(*i).is_some()).map(|(i, q)| q.bus_label(i));
            return l.map_or_else(|| a.into(), |l| format!("bus:{l}.{p}"));
        }
        "send" => {
            let of = number.zip(seq).and_then(|(i, q)| q.feeds().find_map(|(strip, f)| Some((strip, f.sends.iter().find(|s| s.id == i)?.bus))).map(|(strip, to)| (strip_of(q, strip), q.bus_label(to))));
            return of.filter(|x| !x.1.is_empty()).map_or_else(|| a.into(), |(strip, to)| format!("{strip}.send:{to}.{p}"));
        }
        "group" => {
            let name = number.zip(seq).and_then(|(i, q)| q.vca(i).map(|v| v.name.clone()).filter(|n| !n.is_empty() && !n.contains(['.', ':', '[']) && q.vcas.iter().filter(|v| v.name == *n).count() == 1));
            return name.map_or_else(|| a.into(), |n| format!("group:{n}.{p}"));
        }
        _ => return a.into(),
    };
    format!("{word}.{p}")
}
/// A picture and its sound have a value of this name, each its own.
fn of_both(name: &str) -> bool {
    OF_BOTH.contains(&name) || schemas::clip_audio().def(name).is_some() && schemas::clip_video().def(name).is_some()
}
/// Only sound has a value of this name.
pub fn of_sound(name: &str) -> bool {
    OF_SOUND.contains(&name) || schemas::clip_audio().def(name).is_some() && schemas::clip_video().def(name).is_none()
}
/// The kind of an effect of a list, and which of that kind it is there.
fn nth<'a>(all: impl Iterator<Item = &'a Effect> + Clone, fx: Id) -> Option<(String, usize)> {
    let e = all.clone().find(|e| e.id == fx)?;
    Some((e.kind.clone(), all.take_while(|x| x.id != fx).filter(|x| x.kind == e.kind).count() + 1))
}
fn strip_of(q: &Sequence, id: Id) -> String {
    if q.bus(id).is_some() { format!("bus:{}", q.bus_label(id)) } else { format!("track:{}", q.track_label(id)) }
}
/// Everything beside a clip that has effects, by its name.
fn strips_with(q: &Sequence) -> impl Iterator<Item = (String, &Vec<Effect>)> {
    let tracks = q.tracks().flat_map(move |t| [(format!("track:{}", q.track_label(t.id)), if t.kind == TrackKind::Audio { &t.afx } else { &t.fx })]);
    let buses = q.buses.iter().map(move |b| (format!("bus:{}", q.bus_label(b.id)), &b.afx));
    tracks.chain(buses).chain([("master".to_string(), &q.master_fx), ("timeline".to_string(), &q.fx)])
}
// ------------------------------------------------------------------ what can be taught
/// The tables in which a name is looked for; none: it is known only where the thing is (a composition, a plug-in that is not here).
fn tables(name: &str) -> Vec<&'static ParamSchema> {
    let effect = |k: &str| schemas::video_fx(k).into_iter().chain(schemas::audio_fx(k)).collect::<Vec<_>>();
    if let Some((_, r)) = on_strip(name) {
        return fx_kind(r).map_or_else(|| vec![schemas::send()], |x| effect(x.0));
    }
    if let Some((k, ..)) = fx_kind(name) {
        return effect(k);
    }
    match name.split(['.', ':']).next().unwrap_or("") {
        "selected" | "clip" => vec![schemas::clip_video(), schemas::clip_audio(), own::clip()],
        "sound" => vec![schemas::clip_audio(), own::clip()],
        "node" => vec![schemas::node(), own::node()],
        "title" => vec![schemas::title()],
        "window" | "mask" => vec![schemas::window(), own::window()],
        "track" | "strip" => vec![schemas::track_audio(), own::track(), schemas::title()],
        "bus" => vec![schemas::track_audio(), crate::tools::mixer::bus_table()],
        "master" => vec![schemas::track_audio()],
        "send" => vec![schemas::send()],
        "group" => vec![schemas::vca(), crate::tools::mixer::vca_table()],
        _ => vec![],
    }
}
/// What a control can be taught is a number, a switch or a list of a clip, a photo, what they are made of, or the mixer. Anything else is refused here, when it is taught, and not
/// when the control is moved.
pub fn teachable(name: &str) -> Result<()> {
    const NOT: [&str; 9] = ["project", "app", "timeline", "media", "bin", "still", "job", "marker", "trim"];
    let kind = name.split(['.', ':']).next().unwrap_or("");
    if NOT.contains(&kind) && on_strip(name).is_none() {
        bail!("{name} is no value of a clip, a photo or the mixer: a control has only those")
    }
    // (title:12.chars[0-5].size: of some letters of one text)
    ensure!(!name.contains(".chars["), "{name} is of a part of a text: a control cannot set it");
    let p = name.rsplit_once('.').map_or("", |x| x.1);
    let (id, at) = part(p);
    if let Some(v) = name.strip_prefix("photo.") {
        ensure!(photo_value(v), "{name} is no number and no switch of a photo: a control has only those");
        return Ok(());
    }
    let all = tables(name);
    let Some(d) = all.iter().find_map(|t| t.def(id)) else {
        // (an axis by its own name; what is not known here is seen when it is moved)
        let axis = |t: &&ParamSchema| pn_model::params::axis_of(t, id).is_some();
        ensure!(all.is_empty() || all.iter().any(axis), "{} has no parameter '{id}'", name.rsplit_once('.').map_or(name, |x| x.0));
        return Ok(());
    };
    fits(name, d, at)
}
/// A value that no control can have, whatever it is of.
#[derive(Debug)]
struct Unfit(String);
impl std::fmt::Display for Unfit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Unfit {}
fn fits(name: &str, d: &ParamDef, at: Option<usize>) -> Result<()> {
    let form = || {
        ensure!(d.ty != ParamType::Str, "{name} is a text: a control cannot set it");
        ensure!(d.ty != ParamType::Color || at.is_some(), "{name} is a colour: a control cannot set it");
        ensure!(d.ty.comps() == 1 || at.is_some_and(|i| i < d.ty.comps()), "{name} has {} numbers: {name}[0] is the first", d.ty.comps());
        Ok(())
    };
    form().map_err(|e| Unfit(e.to_string()).into())
}
/// `teachable` of a value that is there: also of what only the thing knows (a composition, a plug-in).
pub fn teachable_there(app: &App, address: &str) -> Result<()> {
    teachable(&looked_at(app.project().active().map(|q| &**q), address))?;
    let Some(q) = app.project().active().cloned().filter(|_| !is_looked(address) && !address.starts_with("strip:") && on_strip(address).is_none()) else { return Ok(()) };
    // (that the thing is not there is no reason: it may be in the next project)
    match spot(app, &q, address, Time::ZERO) {
        Err(e) if e.is::<Unfit>() => Err(e),
        _ => Ok(()),
    }
}
/// The values of `photo op=edit` that a control can have: those that the Photo page shows as one number or one switch.
fn photo_value(v: &str) -> bool {
    const REST: [&str; 15] = ["raw_lens", "lens_blur_blades", "straighten", "vertical", "horizontal", "distortion", "edge_distortion", "profile_amount", "look_amount", "raw_temperature", "raw_tint", "lens_blur", "hdr", "hdr_amount", "grading_balance"];
    REST.contains(&v) || crate::tools::photo_values::is(v) || crate::tools::photo_effects::ALL.iter().any(|e| e.0 == v)
}
// ------------------------------------------------------------------ what it means now
/// What is looked at, where no window says which row it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    /// Clips, the one that is looked at first.
    pub clips: Vec<Id>,
    /// A node of each of them.
    pub nodes: Vec<(Id, Id)>,
    /// A window of the first node; a transition, and whether it is the one at the beginning of its clip; (composition, node).
    pub window: Option<Id>,
    pub transition: Option<(Id, bool)>,
    pub comp: Option<(Id, Id)>,
    /// First strip of the bank.
    pub bank: usize,
}
/// The clips that carry the sound of one: itself, or what is linked to it.
pub fn sound_of(seq: &Sequence, clip: Id) -> Vec<Id> {
    match seq.find(clip) {
        Some((t, ..)) if t.kind == TrackKind::Audio => vec![clip],
        Some((_, _, c)) if c.link != 0 => seq.audio.iter().flat_map(|t| &t.clips).filter(|x| x.link == c.link).map(|x| x.id).collect(),
        _ => vec![],
    }
}
/// The addresses that a name means now: of everything that is chosen, the first one first. What has no such value is left out, unless it is the first.
pub fn addresses(seq: &Sequence, c: &Chosen, name: &str) -> Result<Vec<String>> {
    let clips = || if c.clips.is_empty() { Err(anyhow!("no clip is chosen, and none lies under the playhead")) } else { Ok(&c.clips) };
    if let Some((strip, r)) = on_strip(name) {
        return of_strip(seq, strip, r).map(|a| vec![a]);
    }
    if let Some((kind, n, p)) = fx_kind(name) {
        let mut v = vec![];
        for (i, id) in clips()?.iter().enumerate() {
            let k = seq.clip(*id).with_context(|| format!("there is no clip:{id}"))?;
            // (the effects of its sound stand in the Inspector too)
            let of = std::iter::once(k).chain(sound_of(seq, *id).into_iter().filter(|s| s != id).filter_map(|s| seq.clip(s)));
            let e = of.flat_map(|k| k.fx.iter().chain(&k.afx)).filter(|e| e.kind == kind).nth(n - 1);
            match e {
                Some(e) => v.push(format!("fx:{}.{p}", e.id)),
                None => ensure!(i > 0, "what is chosen has no effect of the kind {kind}{}", if n > 1 { format!(" #{n}") } else { String::new() }),
            }
        }
        return Ok(v);
    }
    if let Some((w, p)) = LOOKED.iter().find_map(|(w, _)| Some((*w, name.strip_prefix(w)?))) {
        return Ok(match w {
            "selected." if !of_sound(part(p).0) => clips()?.iter().map(|i| format!("clip:{i}.{p}")).collect(),
            "selected." | "sound." => {
                let v: Vec<String> = clips()?.iter().flat_map(|i| sound_of(seq, *i)).map(|i| format!("clip:{i}.{p}")).collect();
                ensure!(!v.is_empty(), "{} is of sound, and what is chosen has none", part(p).0);
                v
            }
            "node." => {
                ensure!(!c.nodes.is_empty(), "no node is chosen, and no clip with a grade lies under the playhead");
                // (a clip without a grade: the first change makes its first node)
                c.nodes.iter().map(|(clip, node)| format!("node:{clip}/{}.{p}", node.max(&1))).collect()
            }
            "window." => vec![format!("window:{}.{p}", c.window.context("no window is chosen, and the chosen node has none")?)],
            "transition." => {
                let (end, p) = p.split_once('.').filter(|x| matches!(x.0, "head" | "tail")).map_or((None, p), |(e, p)| (Some(e == "head"), p));
                let own = |head: bool| c.clips.first().and_then(|i| seq.clip(*i)).filter(|k| if head { k.head.is_some() } else { k.tail.is_some() }).map(|k| (k.id, head));
                let alone = || own(true).xor(own(false));
                let (id, head) = c.transition.or_else(|| end.map_or_else(alone, own)).context("no transition is chosen")?;
                vec![format!("transition:{id}.{}.{p}", if head { "head" } else { "tail" })]
            }
            "comp." => {
                let (id, node) = c.comp.context("no node of a composition is chosen")?;
                vec![format!("comp:{id}/{node}.{p}")]
            }
            "photo." => bail!("{name} is a value of the Photo page, which is not open"),
            // title, generator
            w => clips()?.iter().map(|i| format!("{}:{i}.{p}", w.trim_end_matches('.'))).collect(),
        });
    }
    if let Some((n, p)) = name.strip_prefix("strip:").and_then(|r| r.split_once('.')) {
        let n: usize = n.parse().ok().filter(|n| *n >= 1).context("strips count from 1")?;
        let all = super::map::strips(seq);
        let (a, _) = all.get(c.bank + n - 1).with_context(|| format!("there is no strip {} here ({} strips)", c.bank + n, all.len()))?;
        return Ok(vec![format!("{a}.{p}")]);
    }
    Ok(vec![name.into()])
}
/// An effect or a send of a strip, by its kind or the bus that it goes to.
fn of_strip(seq: &Sequence, strip: &str, r: &str) -> Result<String> {
    let called = match strip {
        "master" => "the main output",
        "timeline" => "the timeline",
        s => s.split_once(':').map_or(s, |x| x.1),
    };
    if let Some((kind, n, p)) = fx_kind(r) {
        let e = strips_with(seq).find(|s| s.0 == strip).and_then(|s| s.1.iter().filter(|e| e.kind == kind).nth(n - 1));
        return e.map(|e| format!("fx:{}.{p}", e.id)).with_context(|| format!("{called} has no effect of the kind {kind}{}", if n > 1 { format!(" #{n}") } else { String::new() }));
    }
    let (to, p) = r.strip_prefix("send:").and_then(|r| r.split_once('.')).with_context(|| format!("'{r}' is no parameter"))?;
    let s = seq.feeds().find(|f| strip_of(seq, f.0) == strip).and_then(|f| f.1.sends.iter().find(|s| seq.bus_label(s.bus) == to));
    s.map(|s| format!("send:{}.{p}", s.id)).with_context(|| format!("{called} sends nothing to {to}"))
}
// ------------------------------------------------------------------ the slider that it is
/// What a slider sends.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum To {
    /// `param_set`
    #[default]
    Param,
    /// `photo op=edit`; `alone`: the photo without its group.
    Photo { alone: bool },
    /// `param_set` of where shadows end and highlights begin, which the Photo page shows as one number (`photo_values::zones`).
    Balance,
}
/// The slider that a control is, from its first movement until it rests or is let go.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Aim {
    /// The addresses of the things that it changes: the value of the first is the one that is shown.
    pub of: Vec<String>,
    pub id: String,
    /// What the command calls it, where that is another name (how much HDR there is and whether there is any are one value); empty: the same.
    pub sent: String,
    pub comp: Option<usize>,
    pub to: To,
    /// Two numbers that keep their ratio (a zoom): the other one goes along.
    pub linked: bool,
    /// Numbers that have one slider (the four sides of a soft edge): all of them get what `comp` gets.
    pub together: Vec<usize>,
    /// Their values differ: each changes by as much (G-50).
    pub apart: bool,
    /// The way of its slider, where that is not the one of the value: from where to where.
    pub way: Option<(f64, f64)>,
    /// What the step is called, as that of the slider; empty: as the value is.
    pub label: String,
}
impl Aim {
    /// One thing alone, by its address.
    pub fn one(address: &str) -> Result<Aim> {
        let (target, id, comp) = params::split_param(address);
        Ok(Aim { of: vec![target], id: id.with_context(|| format!("'{address}' is no parameter"))?, comp, ..Default::default() })
    }
    /// What it is told apart by.
    pub fn key(&self) -> String {
        format!("{}.{}{}", self.of.first().map_or("", |x| x), self.id, self.comp.map_or(String::new(), |c| format!("[{c}]")))
    }
    /// The call that brings the value from where it was (`first`) to `v`. `all`: every one gets that number, also where they differ.
    pub fn call(&self, first: &Spot, v: f64, all: bool) -> super::Move {
        let add = self.apart && !all && matches!(first.kind, Kind::Number | Kind::Whole);
        if self.to == To::Balance {
            use crate::tools::photo_values::{BALANCE_STEP, zones};
            let v = first.set(v);
            let [a, b] = if add { let x = json!({"add": (v - first.value) as f32 * BALANCE_STEP}); [x.clone(), x] } else { zones(v as f32).map(|z| json!(z)) };
            let args = json!({"targets": self.of, "values": {"log_low_range": a, "log_high_range": b}});
            return super::Move { tool: "param_set", args, of: self.of.clone(), id: self.id.clone() };
        }
        let value = first.json(self, v, add);
        let values: serde_json::Map<String, Value> = [(if self.sent.is_empty() { self.id.clone() } else { self.sent.clone() }, value)].into_iter().collect();
        let args = match &self.to {
            To::Param if self.of.len() == 1 => json!({"target": self.of[0], "values": values, "at": "playhead"}),
            To::Param => json!({"targets": self.of, "values": values, "at": "playhead"}),
            To::Balance => Value::Null,
            To::Photo { alone } => json!({"op": "edit", "ids": self.of, "alone": alone, "values": values}),
        };
        super::Move { tool: if let To::Photo { .. } = self.to { "photo" } else { "param_set" }, args, of: self.of.clone(), id: self.id.clone() }
    }
}
/// How a value is moved.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Number,
    /// Without decimals.
    Whole,
    Switch,
    /// One entry after the other: what each is in a command.
    List(Vec<Value>),
}
/// A value as it is now, in the numbers of commands (G-52a).
#[derive(Clone, Debug)]
pub struct Spot {
    pub kind: Kind,
    pub value: f64,
    /// All numbers of the value, and how many there are.
    pub all: [f64; 4],
    pub comps: usize,
    /// The way of the slider, and what can be typed.
    pub lo: f64,
    pub hi: f64,
    pub min: f64,
    pub max: f64,
    pub unit: &'static str,
    pub id: String,
    /// What the value is called: in the window by its word there.
    pub called: String,
    /// So many decimals are sent, as its slider sends them.
    pub digits: Option<u8>,
    /// All of its numbers are set: where it stands was found, and whoever touches it takes over the place.
    pub whole: bool,
    /// How that is said of what the file keeps (bindings of 0.4).
    pub said: Spoken,
}
impl Default for Spot {
    fn default() -> Spot {
        Spot { kind: Kind::Number, value: 0.0, all: [0.0; 4], comps: 1, lo: 0.0, hi: 1.0, min: 0.0, max: 1.0, unit: "", id: String::new(), called: String::new(), digits: None, whole: false, said: Spoken::SAME }
    }
}
impl Spot {
    /// Of a definition as commands say it (`spoken::def`).
    pub fn of(def: &ParamDef, v: [f64; 4], comp: Option<usize>) -> Spot {
        let kind = match def.ty {
            ParamType::Bool => Kind::Switch,
            ParamType::Choice => Kind::List(def.choices.iter().map(|c| json!(c)).collect()),
            ParamType::Int => Kind::Whole,
            _ => Kind::Number,
        };
        let n = |x: f32| x as f64;
        Spot { kind, value: v[comp.unwrap_or(0)], all: v, comps: def.ty.comps(), lo: n(def.smin), hi: n(def.smax), min: n(def.min), max: n(def.max), unit: def.unit, id: def.id.into(), called: def.en.into(), ..Default::default() }.ended()
    }
    /// The ends of a switch and of a list are its own.
    pub fn ended(mut self) -> Spot {
        let top = match &self.kind {
            Kind::Switch => 1.0,
            Kind::List(l) => l.len().saturating_sub(1) as f64,
            _ => return self,
        };
        (self.lo, self.min, self.hi, self.max) = (0.0, 0.0, top, top);
        self
    }
    /// Within what it can be. A number that is set without decimals goes on with them while it is moved: so many clicks are so much of the way.
    pub fn fits(&self, v: f64) -> f64 {
        // (a way of less than one has finer steps)
        let k = if (self.hi - self.lo).abs() < 1.0 { 1e6 } else { 1e4 };
        let v = if matches!(self.kind, Kind::Number | Kind::Whole) { (v * k).round() / k } else { v.round() };
        v.clamp(self.min, self.max.max(self.min))
    }
    /// What is set of it.
    pub fn set(&self, v: f64) -> f64 {
        let k = match (&self.kind, self.digits) {
            (Kind::Number, None) => return v,
            (Kind::Number, Some(d)) => 10f64.powi(d as i32),
            _ => 1.0,
        };
        (v * k).round() / k
    }
    /// As the command reads it.
    fn json(&self, a: &Aim, v: f64, add: bool) -> Value {
        let (v, from) = (self.set(v), self.value);
        let round = |x: f64| if self.kind == Kind::Whole { json!(x.round() as i64) } else { json!((x * 1e6).round() / 1e6) };
        match &self.kind {
            Kind::Switch => return json!(v > 0.5),
            Kind::List(l) => return l.get(v.max(0.0) as usize).cloned().unwrap_or_default(),
            _ => {}
        }
        let Some(c) = a.comp.filter(|_| self.comps > 1) else { return if add { json!({"add": round(v - from)}) } else { round(v) } };
        // (the other one of two that keep their ratio)
        let other = (a.linked && c < 2).then(|| {
            let o = self.all[1 - c];
            (if from.abs() > 1e-6 { o * v / from } else { v }).clamp(self.min, self.max)
        });
        let one = |i: usize| match other {
            _ if i == c || a.together.contains(&i) => Some((v, from)),
            Some(x) if i == 1 - c => Some((x, self.all[i])),
            _ if self.whole => Some((self.all[i], self.all[i])),
            _ => None,
        };
        let rest = if add { json!(0) } else { Value::Null };
        let list: Vec<Value> = (0..self.comps).map(|i| one(i).map_or(rest.clone(), |(x, was)| round(if add { x - was } else { x }))).collect();
        if add { json!({"add": list}) } else { json!(list) }
    }
    pub fn name(&self) -> String {
        if self.called.is_empty() { self.id.clone() } else { self.called.clone() }
    }
}
/// The value at an address as it is now.
pub fn spot(app: &App, seq: &SequenceRef, address: &str, at: Time) -> Result<Spot> {
    let (target, id, comp) = params::split_param(address);
    let id = id.with_context(|| format!("'{address}' is no parameter"))?;
    let t = params::resolve(app, seq, &target)?;
    let p = app.project();
    let kt = params::key_time(&p, seq, &t, Some(at)).unwrap_or(at);
    let mut found = None;
    // (strips are looked at thirty times a second while a desk shows them: without a copy)
    let strip = match &t {
        Target::Track(i) => seq.audio.iter().find(|t| t.id == *i).map(|t| &t.audio),
        Target::Bus(i) => seq.buses.iter().find(|b| b.id == *i).map(|b| &b.audio),
        Target::Master => Some(&seq.master),
        _ => None,
    };
    let table = schemas::track_audio();
    // what the thing has of its own: its speed, its fades, whether it is on
    let mine = own::table(&t).and_then(|s| s.def(&id)).and_then(|d| Some((d, own::get(&p, Some(seq), &t, &id)?)));
    match (strip, table.find(&id), mine) {
        (Some(ps), Some(i), _) => found = Some((table.defs[i].clone(), params::current(&p, seq, &t, ps, table, i, kt), table.id)),
        (_, _, Some((d, v))) => {
            fits(address, d, comp)?;
            let v = pn_model::params::parse_value(d, &v)?;
            return Ok(Spot::of(d, v.map(f64::from), comp));
        }
        _ => {
            let mut draft = params::to_read(&p, seq.id, &t);
            params::with_sets(&mut draft, seq.id, &t, |ps, s| {
                if found.is_none() && let Some(i) = s.find(&id) {
                    found = Some((s.defs[i].clone(), params::current(&p, seq, &t, ps, s, i, kt), s.id))
                }
                Ok(())
            })?;
        }
    }
    let (def, v, schema) = found.with_context(|| format!("{target} has no parameter '{id}'"))?;
    // the number that param_set takes, along the slider of the window
    let said = pn_model::spoken::of(schema, &id);
    let (def, v) = (pn_model::spoken::def(schema, &def), v.map(|x| said.show32(x) as f64));
    fits(address, &def, comp)?;
    Ok(Spot { said, ..Spot::of(&def, v, comp) })
}
