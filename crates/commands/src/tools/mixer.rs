//! Buses, sends, fader groups, linked strips and channel formats of tracks.
use super::params::{Target, with_sets};
use super::*;
use pn_model::schemas::{ch, on, txt};
use std::sync::Arc;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "audio_bus", title: "Buses and sends", zh: "总线与发送", core: false, ro: false, destr: true, idem: false, ops: &["list", "add", "remove", "set", "move", "route", "send", "send_remove", "group", "group_remove", "coalesce", "link", "unlink", "objects"],
            desc: "Submixes, effect returns, sends and fader groups of a timeline. op=list ; add(name?, sources?, how=route|send, level?, format=stereo|mono|5.1|7.1|ambisonic) makes a bus (\"B1\", bus:12) and routes the sources (track:A1, bus:B2) to it, or gives each a send; ambisonic is a sound field: recorded fields and clips that were put into it (param_set field_on, field_azimuth, field_elevation, field_spread) are heard where they are, on the loudspeakers of what it goes into ; remove(bus): what went there goes where the bus went ; set(bus | group, values:{name, muted, solo, label, format of a bus, as in add}; the format of the main output: track op=set track=master) ; move(bus, index) ; route(sources, to=main|bus:B1|none, channels?) the output behind the fader (none: only its sends); in a main output or bus of 5.1 or 7.1 channels says where it goes: panned (by pan, pan_depth, divergence, lfe of its strip; default), front, center, lfe, surround, rear ; send(source, to, level=0, pan?, pre=false, on?) adds or changes a send ; send_remove(source, to) ; group(sources, name? or group?) puts faders under one group fader (VCA), group=none takes them out; a group can be a source (group:7) and lies in another one then: gains add up in dB, mute and solo of each count for all in it ; group_remove(group): its members stand under the one it was in ; coalesce(group) puts what the group fader does, with its automation, into the faders of its members and stands at 0 after that; nothing sounds different ; link(sources, params?, name? | link, on?) links controls: what is changed at one strip is changed at the others by as much (frequencies by their ratio, switches and choices become the same); params: ids of strip parameters, eq, gate, compressor, limiter, duck, surround, muted, solo, automation (default volume, mute, muted, solo); with link it adds sources, replaces params, on=false lets each move alone ; unlink(link, sources?) takes strips out, without sources all ; objects(path?, from?, to?, overwrite?) writes the timeline as a bed and objects (clips in the sound field: param_set field_on) into a BW64 file with the Audio Definition Model (ITU-R BS.2076); without path it says what would be in it; layout=5.1.2|5.1.4|7.1.2|7.1.4|9.1.4|10.2|11.1|13.1|22.2: one bed of PCM on those loudspeakers instead, the objects panned into it; media=media:7 opens such a file as a timeline. Faders, EQ, effects: param_set / fx with target bus:B1; sends param_set target send:34 (level, pan, pre, on); group faders param_set target group:7 {volume}. Latency of effects on buses is compensated. Circles are refused.",
            schema: || obj(json!({"bus": st("bus:12, B1 or a name."), "group": st("group:7, a name, or none."), "link": st("link:9 or a name."), "params": strs("link: what is linked."), "name": st("Name of the new bus, group or link."), "sources": strs("Tracks and buses: track:A1, bus:B2; group: groups too."), "source": st("One track or bus."), "to": st("main, none, bus:B1."), "channels": en(&["panned", "front", "center", "lfe", "surround", "rear"], "route: where in 5.1 or 7.1."), "how": en(&["route", "send"], "How the sources reach a new bus (default route)."), "format": en(BUS_FORMATS, "Of a new bus (default stereo)."), "level": num("dB of the send."), "pan": num("-100..100."), "pre": boolean("Before the fader."), "on": boolean("The send, or the link, is on."), "values": free("name, muted, solo, label, format; group of a group."), "index": int("New place."), "path": st("objects: the .wav file to write."), "layout": en(&pn_audio::wide::LAYOUTS.map(|l| l.0), "objects: a bed on these loudspeakers, without objects."), "media": st("objects: media:7, opened as a timeline."), "from": time_s(), "to": time_s(), "overwrite": boolean("objects: replace a file that is there."), "timeline": tl_s()})), run: bus }.into(),
    ]
}
// ---- addresses
pub(crate) fn is_bus_label(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 2 && matches!(b[0], b'B' | b'b') && b[1..].iter().all(u8::is_ascii_digit)
}
pub(crate) fn bus_of(s: &str, seq: &Sequence) -> Result<Id> {
    let names = || if seq.buses.is_empty() { "there are none; add one with audio_bus(op=add)".to_string() } else { seq.buses.iter().map(|b| format!("{} '{}' (bus:{})", seq.bus_label(b.id), b.name, b.id)).collect::<Vec<_>>().join(", ") };
    let k = s.strip_prefix("bus:").unwrap_or(s);
    if is_bus_label(k) {
        let n: usize = k[1..].parse().unwrap_or(0);
        return seq.buses.get(n.wrapping_sub(1)).map(|b| b.id).with_context(|| format!("no bus {k}. Buses: {}", names()));
    }
    let all = seq.buses.iter().map(|b| (b.id, b.name.to_string(), seq.bus_label(b.id)));
    if let Some(id) = crate::reasons::called("bus", k, all)? {
        return Ok(id);
    }
    let id = parse_id(k).with_context(|| format!("'{s}' is not a bus. Buses: {}", names()))?;
    ensure!(seq.bus(id).is_some(), "no bus:{id}. Buses: {}", names());
    Ok(id)
}
pub(crate) fn group_of(s: &str, seq: &Sequence) -> Result<Id> {
    let k = s.strip_prefix("group:").unwrap_or(s);
    if let Some(v) = seq.vcas.iter().find(|v| parse_id(k) == Some(v.id)) {
        return Ok(v.id);
    }
    let all = seq.vcas.iter().map(|v| (v.id, v.name.to_string(), String::new()));
    if let Some(id) = crate::reasons::called("group", k, all)? {
        return Ok(id);
    }
    bail!("no group '{s}'. Groups: {}", if seq.vcas.is_empty() { "none".into() } else { seq.vcas.iter().map(|v| format!("'{}' (group:{})", v.name, v.id)).collect::<Vec<_>>().join(", ") })
}
/// Strips whose controls move together.
fn link_of(s: &str, seq: &Sequence) -> Result<Id> {
    let k = s.strip_prefix("link:").unwrap_or(s);
    if let Some(l) = seq.linked.iter().find(|l| parse_id(k) == Some(l.id)) {
        return Ok(l.id);
    }
    let all = seq.linked.iter().map(|l| (l.id, l.name.to_string(), String::new()));
    if let Some(id) = crate::reasons::called("link", k, all)? {
        return Ok(id);
    }
    bail!("no link '{s}'. Links: {}", if seq.linked.is_empty() { "none".into() } else { seq.linked.iter().map(|l| format!("'{}' (link:{})", l.name, l.id)).collect::<Vec<_>>().join(", ") })
}
/// What an edit changed at linked strips follows at the others; what could not is told.
pub(crate) fn linked(before: &Project, p: &mut Project) {
    for l in pn_model::linked::spread(before, p) {
        let who = p.seq(l.seq).map(|s| strip_name(s, l.strip)).unwrap_or_default();
        crate::value::warn(match l.limit {
            true => format!("{who} is linked: its {} is at its limit and did not go all the way", l.param),
            false => format!("{who} is linked: its {} did not follow, its keyframes or those of the other strip repeat", l.param),
        })
    }
}
/// A control of these strips is moved so that everything sounds as it did: what they are linked with does not follow, and that is told.
pub(super) fn alone(s: &mut Sequence, strips: &[Id], param: &str) {
    for (one, stay) in pn_model::linked::alone(s, strips, param) {
        let names = |v: &[Id]| v.iter().map(|i| strip_name(s, *i)).collect::<Vec<_>>().join(", ");
        crate::value::warn(format!("{} is linked with {}, which did not follow: nothing sounds different", strip_name(s, one), names(&stay)))
    }
}
/// The owner of a send.
pub(crate) fn send_owner(seq: &Sequence, send: Id) -> Option<Id> {
    seq.feeds().find(|(_, f)| f.sends.iter().any(|s| s.id == send)).map(|x| x.0)
}
/// A track or bus as a source of sound.
fn strip_of(s: &str, seq: &Sequence) -> Result<Id> {
    if s.starts_with("bus:") || is_bus_label(s) {
        return bus_of(s, seq);
    }
    if !s.starts_with("track:") && seq.buses.iter().any(|b| b.name == s) {
        return bus_of(s, seq);
    }
    let id = track_of(&json!(s.strip_prefix("track:").unwrap_or(s)), seq)?;
    ensure!(seq.audio.iter().any(|t| t.id == id), "'{s}' is not an audio track");
    Ok(id)
}
/// "track:A1", "bus:B2", "master".
pub(crate) fn strip_name(seq: &Sequence, id: Id) -> String {
    match id {
        0 => "master".into(),
        i if seq.bus(i).is_some() => format!("bus:{}", seq.bus_label(i)),
        i if seq.vca(i).is_some() => format!("group:{i}"),
        i => format!("track:{}", seq.track_label(i)),
    }
}
fn to_of(a: &Args, seq: &Sequence) -> Result<Option<Id>> {
    Ok(match a.str("to").context("'to' is required: main, none or a bus")? {
        "main" | "master" => Some(0),
        "none" => None,
        s => Some(bus_of(s, seq)?),
    })
}
fn sources(a: &Args, seq: &Sequence) -> Result<Vec<Id>> {
    let mut v = a.strings("sources");
    v.extend(a.str("source").map(String::from));
    v.iter().map(|s| strip_of(s, seq)).collect()
}
pub(crate) fn feed_json(seq: &Sequence, id: Id, f: &Feed) -> Value {
    let sc = schemas::send();
    let sends: Vec<Value> = f
        .sends
        .iter()
        .map(|s| {
            let v = |k: &str| s.params.float(sc, k, Time::ZERO);
            json!({"send": format!("send:{}", s.id), "to": strip_name(seq, s.bus), "level": pn_model::num(v("level")), "pan": pn_model::num(v("pan")), "pre": v("pre") > 0.5, "on": v("on") > 0.5, "animated": s.params.any_animated()})
        })
        .collect();
    let mut o = json!({"source": strip_name(seq, id), "out": if f.sends_only { "none".into() } else if f.out == 0 { "main".to_string() } else { strip_name(seq, f.out) }, "sends": sends, "automation": f.auto.id()});
    if f.vca != 0 {
        o["group"] = json!(format!("group:{}", f.vca))
    }
    o["format"] = json!(f.format.id());
    // it only means something where there is more than stereo
    if f.channels != BedChannels::Panned || seq.beds() {
        o["channels"] = json!(f.channels.id())
    }
    o
}
fn list(seq: &Sequence) -> Value {
    let heard = Heard::of(seq);
    let buses: Vec<Value> = seq
        .buses
        .iter()
        .map(|b| with(feed_json(seq, b.id, &b.feed), json!({"bus": format!("bus:{}", b.id), "label": seq.bus_label(b.id), "name": b.name, "muted": b.muted, "solo": b.solo, "heard": heard.sounds(b.id), "effects": b.afx.len(), "fed_by": seq.feeds().filter(|(_, f)| f.goes_to(b.id)).map(|(i, _)| strip_name(seq, i)).collect::<Vec<_>>()})))
        .collect();
    let tracks: Vec<Value> = seq.audio.iter().map(|t| with(feed_json(seq, t.id, &t.feed), json!({"heard": heard.sounds(t.id)}))).collect();
    let groups: Vec<Value> = seq
        .vcas
        .iter()
        .map(|v| {
            let mut o = json!({"group": format!("group:{}", v.id), "name": v.name, "muted": v.muted, "solo": v.solo, "volume": pn_model::num(v.params.float(schemas::vca(), "volume", Time::ZERO)), "automated": v.params.animated("volume"), "members": seq.members(v.id).map(|i| strip_name(seq, i)).collect::<Vec<_>>()});
            if v.vca != 0 {
                o["in"] = json!(format!("group:{}", v.vca))
            }
            o
        })
        .collect();
    let links: Vec<Value> = seq.linked.iter().map(|l| json!({"link": format!("link:{}", l.id), "name": l.name, "on": !l.off, "members": l.members.iter().map(|i| strip_name(seq, *i)).collect::<Vec<_>>(), "params": l.params})).collect();
    json!({"main": {"format": seq.main_format.id(), "muted": seq.master_muted}, "buses": buses, "tracks": tracks, "groups": groups, "links": links})
}
/// Puts a track, a bus or a group under a fader group (0: under none).
fn put_under(p: &mut Project, sid: Id, strip: Id, group: Id) -> Result<()> {
    let s = p.seq_mut(sid)?;
    if s.vca(strip).is_some() {
        ensure!(group == 0 || s.groups(group).all(|v| v.id != strip), "group:{strip} is above group:{group}, or the same: that would be a circle");
        s.vca_mut(strip).context("no such group")?.vca = group;
        return Ok(());
    }
    s.feed_mut(strip).context("no such track or bus")?.vca = group;
    Ok(())
}
/// What a group fader does, with its automation, goes into the faders of its members; it stands at 0 after that.
fn coalesce(p: &mut Project, sid: Id, group: Id) -> Result<Value> {
    use pn_model::automation::{Curve, combine};
    let s = p.seq(sid).context("timeline")?.clone();
    let v = s.vca(group).with_context(|| format!("no group:{group}"))?;
    let members: Vec<Id> = s.members(group).collect();
    ensure!(!members.is_empty(), "group:{group} has no members: there is nowhere to put what it does");
    alone(p.seq_mut(sid)?, &members, "volume");
    let repeats = |who: String| format!("the keyframes of the volume of {who} repeat: they cannot be added up (keyframe op=loop takes that away)");
    let of = Curve::of(&v.params, schemas::vca(), "volume").with_context(|| repeats(format!("group:{group}")))?;
    let mut out = vec![];
    for m in members {
        let who = strip_name(&s, m);
        let d = schemas::vca().def("volume").context("volume")?;
        let put = |ps: &mut ParamSet, sc: &'static ParamSchema| -> Result<()> {
            let own = Curve::of(ps, sc, "volume").with_context(|| repeats(who.clone()))?;
            // the bottom of a fader is silence, whatever stands beside it
            let sum = combine(&[&own, &of], true, |x| if x.iter().any(|x| *x <= d.min) { d.min } else { x[0] + x[1] });
            let top = sum.range()[1];
            ensure!(top <= d.max + 1e-3, "{who} would stand at {top:.1} dB, and a fader goes to {:.0} dB: turn group:{group} down first, or the gain of the clips up", d.max);
            sum.put(ps, sc, d)
        };
        match s.vca(m).is_some() {
            true => put(&mut p.seq_mut(sid)?.vca_mut(m).context("group")?.params, schemas::vca())?,
            false => put(p.seq_mut(sid)?.strip_mut(m).context("strip")?.0, schemas::track_audio())?,
        }
        out.push(json!(who));
    }
    p.seq_mut(sid)?.vca_mut(group).context("group")?.params.reset("volume");
    Ok(json!({"members": out}))
}
/// Tracks, buses and, for a fader group, groups.
fn grouped(a: &Args, seq: &Sequence) -> Result<Vec<Id>> {
    let mut v = a.strings("sources");
    v.extend(a.str("source").map(String::from));
    v.iter().map(|s| if s.starts_with("group:") { group_of(s, seq) } else { strip_of(s, seq) }).collect()
}
fn words(a: &Args) -> Result<Option<Vec<String>>> {
    use pn_model::linked::{GROUPS, STATES, known};
    if a.get("params").is_none() {
        return Ok(None);
    }
    let v = a.strings("params");
    ensure!(!v.is_empty(), "params is empty: name what is linked, or leave it out");
    for w in &v {
        ensure!(known(w), "params: '{w}' is not a control of a strip; parameters of a strip (schema_get kind=params id=track_audio), {} or {}", GROUPS.join(", "), STATES.join(", "));
    }
    Ok(Some(v))
}
fn connect(p: &mut Project, sid: Id, from: Id, to: Option<Id>) -> Result<()> {
    let s = p.seq_mut(sid)?;
    if let Some(b) = to.filter(|b| *b != 0) {
        ensure!(!closes_circle(s, from, b), "{} already feeds {}: that would be a circle", strip_name(s, b), strip_name(s, from));
    }
    let f = s.feed_mut(from).context("no such track or bus")?;
    ensure!(to.is_some() || !f.sends.is_empty() || f.sends_only, "it has no sends: without an output nothing of it would be heard; mute it instead");
    match to {
        Some(b) => (f.out, f.sends_only) = (b, false),
        None => (f.out, f.sends_only) = (0, true),
    }
    Ok(())
}
/// Adds a send, or returns the one that is there.
fn send(p: &mut Project, sid: Id, from: Id, to: Id) -> Result<Id> {
    let s = p.seq_mut(sid)?;
    ensure!(to != 0, "a send goes to a bus");
    if let Some(x) = s.feed(from).and_then(|f| f.sends.iter().find(|x| x.bus == to)) {
        return Ok(x.id);
    }
    ensure!(!closes_circle(s, from, to), "{} already feeds {}: that would be a circle", strip_name(s, to), strip_name(s, from));
    ensure!(s.feed(from).is_some_and(|f| f.sends.len() < MAX_SENDS), "no more than {MAX_SENDS} sends");
    let id = p.new_id();
    p.seq_mut(sid)?.feed_mut(from).context("no such track or bus")?.sends.push(SendTo { id, bus: to, ..Default::default() });
    Ok(id)
}
fn bus(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    if a.op() == "objects" {
        return super::adm::run(app, c, a);
    }
    let seq = app.seq(a)?;
    let sid = seq.id;
    if a.op() == "list" {
        return Ok(list(&seq).into());
    }
    let label = match a.op() {
        "add" => "Add bus",
        "remove" => "Remove bus",
        "route" => "Route",
        "send" | "send_remove" => "Send",
        "group" | "group_remove" => "Fader group",
        "coalesce" => "Group fader into its members",
        "link" | "unlink" => "Link strips",
        "move" => "Move bus",
        _ => "Bus",
    };
    let (r, info) = app.mutate(a, label, |p| {
        Ok(match a.op() {
            "add" => {
                let src = sources(a, &seq)?;
                ensure!(seq.buses.len() < MAX_BUSES, "no more than {MAX_BUSES} buses");
                let id = p.new_id();
                let name = a.str("name").map_or_else(|| format!("Bus {}", seq.buses.len() + 1), String::from);
                free_word(&name)?;
                let format = a.str("format").and_then(ChannelFormat::parse).unwrap_or_default();
                p.seq_mut(sid)?.buses.push(Arc::new(Bus { id, name, feed: Feed { format, ..Default::default() }, ..Default::default() }));
                let mut sends = vec![];
                for s in &src {
                    if a.str("how") == Some("send") {
                        let x = send(p, sid, *s, id)?;
                        if let Some(l) = a.f64("level") {
                            set_send(p, sid, x, "level", &json!(l))?
                        }
                        sends.push(format!("send:{x}"));
                    } else {
                        // a submix stands where its tracks stood
                        let f = p.seq(sid).context("timeline")?.feed(*s).context("source")?.clone();
                        if src.len() == 1 || src.iter().all(|s| seq.feed(*s).is_some_and(|g| g.out == f.out)) {
                            if let Some(b) = p.seq_mut(sid)?.bus_mut(id) {
                                b.feed.out = f.out
                            }
                        }
                        connect(p, sid, *s, Some(id))?
                    }
                }
                let s = p.seq(sid).context("timeline")?;
                json!({"bus": format!("bus:{id}"), "label": s.bus_label(id), "sends": sends})
            }
            "remove" => {
                let id = bus_of(a.need("bus")?, &seq)?;
                p.seq_mut(sid)?.remove_bus(id);
                Value::Null
            }
            "move" => {
                let id = bus_of(a.need("bus")?, &seq)?;
                let s = p.seq_mut(sid)?;
                let i = s.buses.iter().position(|b| b.id == id).context("bus")?;
                let b = s.buses.remove(i);
                let to = crate::reasons::place("index", a.i64("index").context("index is required: the new place, 0 = first")?, s.buses.len())?;
                s.buses.insert(to, b);
                json!({"label": s.bus_label(id)})
            }
            "set" => {
                let t = match (a.str("bus"), a.str("group")) {
                    (Some(b), None) => Target::Bus(bus_of(b, &seq)?),
                    (None, Some(g)) => Target::Vca(group_of(g, &seq)?),
                    _ => bail!("give bus or group"),
                };
                let values = a.get("values").and_then(|v| v.as_object()).filter(|v| !v.is_empty()).context("values is required: name, muted, solo, label or format")?;
                for (k, v) in values {
                    // the words of track(op=set)
                    let (k, v) = match k.as_str() {
                        "muted" => ("enabled", json!(!v.as_bool().context("muted must be true/false")?)),
                        k => (k, v.clone()),
                    };
                    let d = objects::table(&t).and_then(|s| s.def(k)).with_context(|| format!("unknown property '{k}' (name, muted, solo, label, format; its sound is set with param_set)"))?;
                    objects::set(app, p, sid, &t, d, &v, None)?
                }
                Value::Null
            }
            "route" => {
                let src = sources(a, &seq)?;
                ensure!(!src.is_empty(), "sources is required (track:A1, bus:B2)");
                let to = if a.get("to").is_some() || a.get("channels").is_none() { Some(to_of(a, &seq)?) } else { None };
                let channels = a.str("channels").map(|c| BedChannels::parse(c).with_context(|| format!("channels is one of {}", BED_CHANNELS.map(|c| c.id()).join(", ")))).transpose()?;
                for s in src {
                    if let Some(to) = to {
                        connect(p, sid, s, to)?
                    }
                    if let Some(c) = channels {
                        p.seq_mut(sid)?.feed_mut(s).context("no such track or bus")?.channels = c
                    }
                }
                Value::Null
            }
            "send" => {
                let src = sources(a, &seq)?;
                ensure!(!src.is_empty(), "source is required (track:A1, bus:B2)");
                let to = to_of(a, &seq)?.context("a send goes to a bus")?;
                let mut out = vec![];
                for s in src {
                    let x = send(p, sid, s, to)?;
                    for k in ["level", "pan", "pre", "on"] {
                        if let Some(v) = a.get(k) {
                            set_send(p, sid, x, k, v)?
                        }
                    }
                    out.push(json!({"source": strip_name(&seq, s), "send": format!("send:{x}")}));
                }
                json!({"sends": out})
            }
            "send_remove" => {
                let src = sources(a, &seq)?;
                ensure!(!src.is_empty(), "source is required (track:A1, bus:B2)");
                let to = to_of(a, &seq)?.context("which bus?")?;
                for s in src {
                    let f = p.seq_mut(sid)?.feed_mut(s).context("no such track or bus")?;
                    ensure!(f.sends.iter().any(|x| x.bus == to), "{} has no send to {}", strip_name(&seq, s), strip_name(&seq, to));
                    f.sends.retain(|x| x.bus != to);
                    ensure!(!f.sends.is_empty() || !f.sends_only, "that was its only way out: route it to main first");
                }
                Value::Null
            }
            "group" => {
                let src = grouped(a, &seq)?;
                ensure!(!src.is_empty(), "sources is required (track:A1, bus:B2, group:7)");
                let g = match a.str("group") {
                    Some("none") => 0,
                    Some(g) => group_of(g, &seq)?,
                    None => {
                        ensure!(seq.vcas.len() < MAX_VCAS, "no more than {MAX_VCAS} groups");
                        let id = p.new_id();
                        let name = a.str("name").map_or_else(|| format!("Group {}", seq.vcas.len() + 1), String::from);
                        p.seq_mut(sid)?.vcas.push(Vca { id, name, ..Default::default() });
                        id
                    }
                };
                for s in src {
                    put_under(p, sid, s, g)?
                }
                if g == 0 { Value::Null } else { json!({"group": format!("group:{g}")}) }
            }
            "coalesce" => coalesce(p, sid, group_of(a.need("group")?, &seq)?)?,
            "link" => {
                let (src, params) = (sources(a, &seq)?, words(a)?);
                let id = match a.str("link") {
                    Some(l) => link_of(l, &seq)?,
                    None => {
                        ensure!(src.len() > 1, "sources: two strips or more are linked (track:A1, bus:B2)");
                        let id = p.new_id();
                        let name = a.str("name").map_or_else(|| format!("Link {}", seq.linked.len() + 1), String::from);
                        let params = pn_model::linked::USUAL.map(String::from).to_vec();
                        p.seq_mut(sid)?.linked.push(Linked { id, name, params, ..Default::default() });
                        id
                    }
                };
                let l = p.seq_mut(sid)?.linked.iter_mut().find(|l| l.id == id).context("link")?;
                for s in src {
                    if !l.members.contains(&s) {
                        l.members.push(s)
                    }
                }
                if let Some(v) = params {
                    l.params = v
                }
                if let Some(n) = a.str("name") {
                    ensure!(!n.trim().is_empty(), "name is empty");
                    l.name = n.into()
                }
                if let Some(on) = a.bool("on") {
                    l.off = !on
                }
                json!({"link": format!("link:{id}")})
            }
            "unlink" => {
                let (id, src) = (link_of(a.need("link")?, &seq)?, sources(a, &seq)?);
                let s = p.seq_mut(sid)?;
                let l = s.linked.iter_mut().find(|l| l.id == id).context("link")?;
                for x in &src {
                    ensure!(l.members.contains(x), "{} is not in link:{id}", strip_name(&seq, *x));
                }
                l.members.retain(|m| !src.contains(m));
                // one strip alone is linked with nothing
                if src.is_empty() || l.members.len() < 2 {
                    s.linked.retain(|l| l.id != id)
                }
                Value::Null
            }
            _ => {
                p.seq_mut(sid)?.remove_vca(group_of(a.need("group")?, &seq)?);
                Value::Null
            }
        })
    })?;
    Ok(with(info, r).into())
}
/// Words that mean something else where a bus is named.
pub(crate) fn free_word(name: &str) -> Result<()> {
    let taken = is_bus_label(name) || ["main", "master", "none"].iter().any(|w| name.eq_ignore_ascii_case(w));
    ensure!(!taken || pn_model::actor() == "person", "'{name}' is no name for a bus: it means {} where a bus is asked for", if is_bus_label(name) { "the bus in that place" } else { "the main output, or no output" });
    Ok(())
}
fn set_send(p: &mut Project, sid: Id, id: Id, k: &str, v: &Value) -> Result<()> {
    with_sets(p, sid, &Target::Send(id), |ps, s| crate::value::set(ps, s, k, v, None, None))?;
    Ok(())
}
// ---- own properties (objects.rs)
const FORMATS: &[&str] = &["stereo", "mono", "5.1", "7.1", "adaptive"];
/// What a bus can be.
const BUS_FORMATS: &[&str] = &["stereo", "mono", "5.1", "7.1", "ambisonic"];
const MODES: &[&str] = &["read", "touch", "latch", "write", "trim"];
static BUS: [ParamDef; 8] = [
    ch("format", "Channel format", "声道格式", BUS_FORMATS, 0, "routing"),
    txt("name", "Name", "名称", "general"),
    on("enabled", "Enabled", "启用", true, "general"),
    ch("label", "Label colour", "标签颜色", objects::LABELS, 0, "general"),
    on("solo", "Solo", "独奏", false, "general"),
    txt("output", "Output", "输出", "routing"),
    txt("group", "Fader group", "推子编组", "routing"),
    ch("automation", "Automation", "自动化", MODES, 0, "routing"),
];
static VCA: [ParamDef; 5] = [
    txt("name", "Name", "名称", "general"),
    on("enabled", "Enabled", "启用", true, "general"),
    ch("label", "Label colour", "标签颜色", objects::LABELS, 0, "general"),
    on("solo", "Solo", "独奏", false, "general"),
    txt("group", "Fader group", "推子编组", "routing"),
];
pub(crate) const TRACK_FORMAT: ParamDef = ch("format", "Channel format", "声道格式", FORMATS, 0, "routing");
pub(crate) const TRACK_AUTO: ParamDef = ch("automation", "Automation", "自动化", MODES, 0, "routing");
pub(crate) const TRACK_OUT: ParamDef = txt("output", "Output", "输出", "routing");
pub(crate) const TRACK_GROUP: ParamDef = txt("group", "Fader group", "推子编组", "routing");
pub(crate) fn bus_table() -> &'static ParamSchema {
    static S: ParamSchema = ParamSchema { id: "bus", en: "Bus", zh: "总线", category: "object", defs: &BUS, flags: 0 };
    &S
}
pub(crate) fn vca_table() -> &'static ParamSchema {
    static S: ParamSchema = ParamSchema { id: "group", en: "Fader group", zh: "推子编组", category: "object", defs: &VCA, flags: 0 };
    &S
}
fn label(l: LabelColor) -> Value {
    serde_json::to_value(l).unwrap_or_default()
}
/// Output, group, automation and format of a track or bus.
pub(crate) fn feed_value(seq: &Sequence, id: Id, key: &str) -> Option<Value> {
    let f = seq.feed(id)?;
    Some(match key {
        "output" => json!(if f.sends_only { "none".into() } else if f.out == 0 { "main".into() } else { format!("bus:{}", f.out) }),
        "group" => json!(if f.vca == 0 { String::new() } else { format!("group:{}", f.vca) }),
        "automation" => json!(f.auto.id()),
        "format" => json!(f.format.id()),
        _ => return None,
    })
}
pub(crate) fn set_feed(p: &mut Project, sid: Id, id: Id, key: &str, v: &str) -> Result<()> {
    let seq = p.seq(sid).context("timeline")?.clone();
    match key {
        "output" => {
            let to = match v {
                "" | "main" | "master" => Some(0),
                "none" => None,
                b => Some(bus_of(b, &seq)?),
            };
            return connect(p, sid, id, to);
        }
        "group" => {
            let g = if v.is_empty() || v == "none" { 0 } else { group_of(v, &seq)? };
            put_under(p, sid, id, g)?
        }
        "automation" => p.seq_mut(sid)?.feed_mut(id).context("no such track or bus")?.auto = AutoMode::parse(v).with_context(|| format!("automation is one of {}", MODES.join(", ")))?,
        _ => {
            let bus = seq.bus(id).is_some();
            ensure!(bus || seq.audio.iter().any(|t| t.id == id), "only audio tracks and buses have a channel format");
            let of = if bus { &BUS_FORMATS[..] } else { FORMATS };
            let f = ChannelFormat::parse(v).filter(|f| of.contains(&f.id())).with_context(|| format!("format is one of {}", of.join(", ")))?;
            p.seq_mut(sid)?.feed_mut(id).context("no such track or bus")?.format = f
        }
    }
    Ok(())
}
pub(crate) fn get(seq: &Sequence, t: &Target, id: &str) -> Option<Value> {
    Some(match t {
        Target::Bus(b) => {
            let b = seq.bus(*b)?;
            match id {
                "name" => json!(b.name),
                "enabled" => json!(!b.muted),
                "label" => label(b.label),
                "solo" => json!(b.solo),
                k => return feed_value(seq, b.id, k),
            }
        }
        Target::Vca(v) => {
            let v = seq.vca(*v)?;
            match id {
                "name" => json!(v.name),
                "enabled" => json!(!v.muted),
                "label" => label(v.label),
                "solo" => json!(v.solo),
                "group" => json!(if v.vca == 0 { String::new() } else { format!("group:{}", v.vca) }),
                _ => return None,
            }
        }
        _ => return None,
    })
}
/// `text` is the value of a text or choice.
pub(crate) fn set(p: &mut Project, sid: Id, t: &Target, key: &str, text: &str, on: bool, color: LabelColor) -> Result<()> {
    match t {
        Target::Bus(id) => {
            if matches!(key, "output" | "group" | "automation" | "format") {
                return set_feed(p, sid, *id, key, text);
            }
            let b = p.seq_mut(sid)?.bus_mut(*id).with_context(|| format!("no bus:{id}"))?;
            match key {
                "name" => {
                    free_word(text)?;
                    b.name = text.into()
                }
                "enabled" => b.muted = !on,
                "label" => b.label = color,
                _ => b.solo = on,
            }
        }
        Target::Vca(id) => {
            if key == "group" {
                let seq = p.seq(sid).context("timeline")?.clone();
                let g = if text.is_empty() || text == "none" { 0 } else { group_of(text, &seq)? };
                return put_under(p, sid, *id, g);
            }
            let v = p.seq_mut(sid)?.vca_mut(*id).with_context(|| format!("no group:{id}"))?;
            match key {
                "name" => v.name = text.into(),
                "enabled" => v.muted = !on,
                "label" => v.label = color,
                _ => v.solo = on,
            }
        }
        _ => bail!("not a bus or group"),
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_engine::Engine;
    fn app(tracks: usize) -> Arc<App> {
        let mut p = Project { next_id: 100, ..Default::default() };
        let t = |id: Id| Arc::new(Track { id, kind: TrackKind::Audio, ..Default::default() });
        let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), audio: (0..tracks as Id).map(|i| t(60 + i)).collect(), ..Default::default() });
        p.active_sequence = id;
        App::new(Engine::with(Document::new(p)))
    }
    fn call(a: &App, tool: &str, v: Value) -> Result<Value> {
        a.call(&Ctx::none(), tool, v).map(|o| o.json)
    }
    #[test]
    fn buses_sends_and_groups_are_made_wired_and_undone() {
        let a = app(3);
        let before = a.engine.doc.snapshot();
        let r = call(&a, "audio_bus", json!({"op": "add", "name": "Dialogue", "sources": ["track:A1", "A2"]})).unwrap();
        assert_eq!(r["label"], "B1");
        call(&a, "audio_bus", json!({"op": "add", "name": "Reverb", "sources": ["A1", "B1"], "how": "send", "level": -12})).unwrap();
        call(&a, "fx", json!({"op": "add", "target": "bus:Reverb", "type": "reverb", "values": {"mix": 100}})).unwrap();
        call(&a, "param_set", json!({"target": "bus:B1", "values": {"volume": -3, "eq_on": true, "label": "blue"}})).unwrap();
        let l = call(&a, "audio_bus", json!({"op": "list"})).unwrap();
        assert!(l["buses"][0]["fed_by"] == json!(["track:A1", "track:A2"]) && l["buses"][1]["effects"] == 1 && l["tracks"][0]["out"] == "bus:B1", "{l}");
        assert_eq!(l["tracks"][0]["sends"][0]["level"], -12.0);
        let send = l["tracks"][0]["sends"][0]["send"].as_str().unwrap().to_string();
        call(&a, "param_set", json!({"target": send, "values": {"pre": true, "level": {"add": 2}}})).unwrap();
        let s = a.engine.doc.snapshot().active().unwrap().clone();
        assert_eq!(s.audio[0].feed.sends[0].params.float(schemas::send(), "level", Time::ZERO), -10.0);
        assert_eq!(s.buses[0].audio.float(schemas::track_audio(), "volume", Time::ZERO), -3.0);
        // circles are refused with words, and change nothing
        for v in [json!({"op": "route", "sources": ["bus:Reverb"], "to": "B1"}), json!({"op": "send", "source": "B2", "to": "B2"}), json!({"op": "send", "source": "B2", "to": "B1"})] {
            let e = format!("{:#}", call(&a, "audio_bus", v).unwrap_err());
            assert!(e.contains("circle"), "{e}");
        }
        // groups
        let g = call(&a, "audio_bus", json!({"op": "group", "sources": ["A1", "A3"], "name": "Speech"})).unwrap()["group"].as_str().unwrap().to_string();
        call(&a, "param_set", json!({"target": g, "values": {"volume": -6}})).unwrap();
        call(&a, "audio_bus", json!({"op": "set", "group": "Speech", "values": {"muted": true}})).unwrap();
        let l = call(&a, "audio_bus", json!({"op": "list"})).unwrap();
        assert!(l["groups"][0]["volume"] == -6.0 && l["groups"][0]["muted"] == true && l["tracks"][0]["heard"] == false && l["tracks"][1]["heard"] == true, "{l}");
        call(&a, "audio_bus", json!({"op": "group", "sources": ["A3"], "group": "none"})).unwrap();
        // removing a bus keeps its tracks audible
        call(&a, "audio_bus", json!({"op": "remove", "bus": "B1"})).unwrap();
        let l = call(&a, "audio_bus", json!({"op": "list"})).unwrap();
        assert!(l["tracks"][1]["out"] == "main" && l["buses"].as_array().unwrap().len() == 1, "{l}");
        assert!(pn_model::validate::validate(&a.engine.doc.snapshot()).is_empty());
        while a.engine.doc.undo() {}
        assert_eq!(*a.engine.doc.snapshot(), *before);
    }
    #[test]
    fn formats_automation_and_outputs_are_parameters_of_the_track() {
        let a = app(1);
        call(&a, "audio_bus", json!({"op": "add"})).unwrap();
        call(&a, "track", json!({"op": "set", "track": "A1", "values": {"format": "5.1", "automation": "touch", "output": "B1"}})).unwrap();
        let v = call(&a, "param_get", json!({"target": "track:A1", "params": ["format", "automation", "output"], "all": true})).unwrap();
        assert!(v.to_string().contains("5.1") && v.to_string().contains("touch"), "{v}");
        call(&a, "param_set", json!({"target": "track:A1", "values": {"format": "mono", "delay": 12.5, "phase": true, "width": 50}})).unwrap();
        let s = a.engine.doc.snapshot().active().unwrap().clone();
        assert_eq!((s.audio[0].feed.format, s.audio[0].feed.auto), (ChannelFormat::Mono, AutoMode::Touch));
        assert_eq!(s.audio[0].audio.float(schemas::track_audio(), "delay", Time::ZERO), 12.5);
        let e = format!("{:#}", call(&a, "track", json!({"op": "set", "track": "A1", "values": {"format": "9.1"}})).unwrap_err());
        assert!(e.contains("stereo") && e.contains("7.1"), "{e}");
    }
    #[test]
    fn listening_changes_nothing_but_what_is_heard() {
        let a = app(1);
        a.engine.sound.set_silent();
        let rev = a.engine.doc.revision();
        let r = call(&a, "audio_monitor", json!({"op": "set", "mode": "mono", "dim": -20})).unwrap();
        assert!(r["mode"] == "mono" && r["dim"] == -20.0, "{r}");
        assert_eq!(a.engine.doc.revision(), rev);
        assert!(call(&a, "audio_monitor", json!({"op": "set"})).is_err());
        call(&a, "audio_monitor", json!({"op": "set", "mode": "stereo", "dim": 0})).unwrap();
    }
}
