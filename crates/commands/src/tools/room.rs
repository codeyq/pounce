//! The control room: what only the listener hears. Nothing here is in the project, in a meter or in a render.
use super::*;
use pn_audio::listen::{DELAY_MAX, Generator, LISTEN_MODES, Listen, ListenMode, SIGNALS, Signal};
use pn_engine::speakers::{self, Speakers};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "audio_monitor", title: "Listen", zh: "监听", core: false, ro: false, destr: false, idem: true, ops: &["state", "set", "signal", "speakers", "speakers_save", "speakers_use", "speakers_remove"],
            desc: "What only the listener hears (renders and meters are not changed). op=state ; set(mode=stereo|mono|left|right|side|swap, dim? dB, e.g. -20, 0 = off, mute?, level? dB of the room, reference? dB, at_reference? the room stands at its reference level instead of level, source=main|bus:B1 what is heard, a bus behind its fader; binaural: recordings of sound fields that come to two channels are heard on headphones around the head (Turn, Tilt and Roll of a clip turn a field), follow_head: headphones that report their motion turn them with the head (the application asks macOS; state says tracking), head: [yaw, pitch, roll] degrees where the head points when it is not followed); mono tells what is lost on one loudspeaker, side plays only what mono loses ; signal(signal=off|tone|pink|white|beep, dbfs=-20, hz=1000, every=1 seconds from beep to beep, to=both|left|right) in the place of the programme, through level, trims and delays: dBFS as AES17 counts (RMS against that of a full-scale sine), noise has 20 Hz to 20 kHz ; speakers lists the sets of loudspeakers of this Mac ; speakers_save(name, device?, channels? [left, right] of the device, trim? [left, right] dB, delay? [left, right] ms, overwrite?) ; speakers_use(name; \"\": as the settings say) ; speakers_remove(name). Solo tracks and buses with track(op=set) and audio_bus(op=set).",
            schema: || obj(json!({"mode": en(&["stereo", "mono", "left", "right", "side", "swap"], "What is heard."), "dim": num("dB, 0 = not dimmed."), "mute": boolean("Nothing is heard."), "level": num("dB of the room, -100 to 12."), "reference": num("dB of the reference level; kept on this Mac."), "at_reference": boolean("The room stands at its reference level."), "source": st("main or bus:B1."), "binaural": boolean("Sound fields heard around the head."), "follow_head": boolean("binaural: turned with headphones that report their motion."), "head": nums("binaural: [yaw, pitch, roll] degrees where the head points when it is not followed."), "signal": en(&["off", "tone", "pink", "white", "beep"], "Test signal."), "dbfs": num("signal: -100 to 0 dBFS."), "hz": num("signal: of tone and beep."), "every": num("signal: seconds from beep to beep."), "to": en(&["both", "left", "right"], "signal: where."), "name": st("Of a set of loudspeakers."), "device": st("Output device, by name or identifier; default: the one of the settings."), "channels": ints("[left, right], from 1."), "trim": nums("[left, right] dB, -60 to 12."), "delay": nums("[left, right] ms, 0 to 100."), "overwrite": boolean("Replaces a set of that name.")})), run }.into(),
    ]
}
fn tenth(x: f32) -> f64 {
    (x as f64 * 100.0).round() / 100.0
}
fn one(s: &Speakers, used: &str) -> Value {
    let mut o = json!({"name": s.name, "used": s.name == used, "trim": s.trim, "delay": s.delay});
    if !s.device.is_empty() {
        let d = pn_audio::Player::devices().into_iter().find(|d| d.uid == s.device);
        o["device"] = json!(d.as_ref().map_or(&s.device, |d| &d.name));
        o["connected"] = json!(d.is_some());
    }
    if let Some(c) = s.channels {
        o["channels"] = json!(c)
    }
    o
}
fn list() -> Value {
    let r = speakers::room();
    json!({"speakers": r.sets.iter().map(|s| one(s, &r.used)).collect::<Vec<_>>(), "used": r.used, "reference": r.reference})
}
fn state(app: &App, pl: &pn_audio::Player) -> Value {
    let l = pl.listen();
    let g = l.generator();
    let dim = pn_audio::dsp::math::db(l.dim());
    let (trim, delay) = l.speakers();
    let to = match g.to {
        [true, true] => "both",
        [true, false] => "left",
        _ => "right",
    };
    let p = app.project();
    let bus = pl.listens_at();
    let source = p.active().filter(|s| s.bus(bus).is_some()).map_or("main".into(), |s| mixer::strip_name(s, bus));
    let mut o = json!({"mode": l.mode().id(), "dim": (dim as f64 * 10.0).round() / 10.0, "mute": l.mute(), "level": tenth(l.level()), "reference": tenth(l.reference()), "at_reference": l.at_reference(), "source": source,
        "speakers": speakers::room().used, "trim": trim.map(tenth), "delay": delay.map(tenth), "signal": g.signal.id(), "input": l.input() > 0.0, "input_cut": l.howled()});
    // (said where it is on, as a test signal is)
    let f = pn_audio::sound_field::monitor();
    if f.binaural {
        (o["binaural"], o["follow_head"], o["head"], o["tracking"]) = (json!(true), json!(f.follow), json!(f.turn.map(|x| (x * 10.0).round() / 10.0)), json!(f.tracking));
    }
    if g.signal != Signal::Off {
        o["dbfs"] = json!(tenth(g.level));
        o["to"] = json!(to);
        if matches!(g.signal, Signal::Tone | Signal::Beep) {
            o["hz"] = json!(g.hz)
        }
        if g.signal == Signal::Beep {
            o["every"] = json!(tenth(g.every))
        }
    }
    o
}
fn within(a: &Args, k: &str, range: std::ops::RangeInclusive<f64>, unit: &str) -> Result<Option<f32>> {
    let Some(v) = a.f64(k) else { return Ok(None) };
    ensure!(range.contains(&v), "{k}: {} to {} {unit}, not {v}", range.start(), range.end());
    Ok(Some(v as f32))
}
fn two(a: &Args, k: &str, range: std::ops::RangeInclusive<f64>, unit: &str) -> Result<Option<[f32; 2]>> {
    if a.get(k).is_none() {
        return Ok(None);
    }
    let v: Vec<f64> = a.get(k).and_then(|v| v.as_array()).map(|v| v.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    ensure!(v.len() == 2 && v.iter().all(|x| range.contains(x)), "{k}: [left, right], each {} to {} {unit}", range.start(), range.end());
    Ok(Some([v[0] as f32, v[1] as f32]))
}
/// The bus that is asked for; 0: the main output.
fn source(app: &App, s: &str) -> Result<Id> {
    if matches!(s, "main" | "master") {
        return Ok(0);
    }
    let p = app.project();
    let seq = p.active().context("there are no buses without a timeline")?;
    mixer::bus_of(s, seq)
}
fn set(app: &App, pl: &pn_audio::Player, a: &Args) -> Result<()> {
    let keys = ["mode", "dim", "mute", "level", "reference", "at_reference", "source", "binaural", "follow_head", "head"];
    ensure!(keys.iter().any(|k| a.get(k).is_some()), "give {}", keys.join(", "));
    let l = pl.listen();
    let mode = a.str("mode").map(|m| ListenMode::parse(m).with_context(|| format!("mode is one of {}", LISTEN_MODES.map(|m| m.id()).join(", ")))).transpose()?;
    let dim = a.f64("dim");
    if let Some(d) = dim {
        ensure!((-100.0..=0.0).contains(&d), "dim is 0 (off) to -100 dB");
    }
    let (level, reference) = (within(a, "level", -100.0..=12.0, "dB")?, within(a, "reference", -100.0..=12.0, "dB")?);
    let bus = a.str("source").map(|s| source(app, s)).transpose()?;
    let head: Option<[f64; 3]> = match a.get("head") {
        None => None,
        Some(v) => {
            let x: Vec<f64> = v.as_array().map(|v| v.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            ensure!(x.len() == 3 && x[0].abs() <= 180.0 && x[1].abs() <= 90.0 && x[2].abs() <= 180.0, "head: [yaw, pitch, roll] in degrees, yaw and roll -180 to 180, pitch -90 to 90");
            Some([x[0], x[1], x[2]])
        }
    };
    // (all of it can be: now it is done)
    if let Some(r) = reference {
        speakers::change(|room| {
            room.reference = r;
            Ok(())
        })?;
        l.set_reference(r)
    }
    if let Some(m) = mode {
        l.set_mode(m)
    }
    if let Some(d) = dim {
        l.set_dim(pn_audio::dsp::math::lin(d as f32))
    }
    if let Some(m) = a.bool("mute") {
        l.set_mute(m)
    }
    if let Some(d) = level {
        l.set_level(d)
    }
    if let Some(on) = a.bool("at_reference") {
        l.to_reference(on)
    }
    if let Some(b) = bus {
        pl.listen_at(b)
    }
    if a.get("binaural").is_some() || a.get("follow_head").is_some() || head.is_some() {
        let f = pn_audio::sound_field::monitor();
        pn_audio::sound_field::set_monitor(a.bool("binaural").unwrap_or(f.binaural), a.bool("follow_head").unwrap_or(f.follow), head.unwrap_or(f.turn));
    }
    Ok(())
}
fn signal(l: &Listen, rate: u32, a: &Args) -> Result<()> {
    let was = l.generator();
    let signal = match a.str("signal") {
        Some(s) => Signal::parse(s).with_context(|| format!("signal is one of {}", SIGNALS.map(|s| s.id()).join(", ")))?,
        None => {
            ensure!(was.signal != Signal::Off, "signal is required: {}", SIGNALS.map(|s| s.id()).join(", "));
            was.signal
        }
    };
    let to = match a.str("to") {
        None => was.to,
        Some("both") => [true; 2],
        Some("left") => [true, false],
        Some("right") => [false, true],
        Some(x) => bail!("to is both, left or right, not '{x}'"),
    };
    l.set_generator(Generator {
        signal,
        level: within(a, "dbfs", -100.0..=0.0, "dBFS")?.unwrap_or(was.level),
        hz: within(a, "hz", 10.0..=0.45 * rate as f64, "Hz")?.unwrap_or(was.hz),
        every: within(a, "every", 0.2..=60.0, "seconds")?.unwrap_or(was.every),
        to,
    });
    Ok(())
}
/// A set of loudspeakers as it is asked for: what is left out is as it was.
fn asked(a: &Args, was: Option<&Speakers>) -> Result<Speakers> {
    let name = a.need("name")?.trim().to_string();
    ensure!(!name.is_empty() && name.chars().count() <= 60, "name: 1 to 60 characters");
    let mut s = was.cloned().unwrap_or_default();
    s.name = name;
    let devices = pn_audio::Player::devices();
    if let Some(d) = a.str("device") {
        s.device = match d {
            "" | "default" => String::new(),
            d => devices.iter().find(|x| x.uid == d || x.name.eq_ignore_ascii_case(d)).map(|x| x.uid.clone()).with_context(|| format!("no output device '{d}' is connected. Devices: {}", devices.iter().map(|d| &*d.name).collect::<Vec<_>>().join(", ")))?,
        }
    }
    if a.get("channels").is_some() {
        let v: Vec<u32> = a.get("channels").and_then(|v| v.as_array()).map(|v| v.iter().filter_map(|x| x.as_u64()).map(|x| x as u32).collect()).unwrap_or_default();
        s.channels = match v[..] {
            [] => None,
            [l, r] if l != r && l > 0 && r > 0 => Some([l, r]),
            _ => bail!("channels: two different channels of the device, from 1: [left, right]; [] for those of the settings"),
        }
    }
    let of = devices.iter().find(|d| if s.device.is_empty() { d.is_default } else { d.uid == s.device });
    if let (Some(c), Some(d)) = (s.channels, of) {
        ensure!(c.iter().all(|c| *c <= d.channels), "channels: '{}' has {} channels, not {}-{}", d.name, d.channels, c[0], c[1]);
    }
    if let Some(t) = two(a, "trim", -60.0..=12.0, "dB")? {
        s.trim = t
    }
    if let Some(d) = two(a, "delay", 0.0..=DELAY_MAX * 1000.0, "ms")? {
        s.delay = d
    }
    Ok(s)
}
/// Changes what is kept of loudspeakers on this Mac; a rehearsal asks whether it could be, and changes nothing.
fn keep(app: &App, a: &Args, f: impl FnOnce(&mut speakers::Room) -> Result<()>) -> Result<()> {
    if app.rehearsing(a) {
        return f(&mut (*speakers::room()).clone());
    }
    speakers::change(f)?;
    app.engine.sound.speakers_changed();
    Ok(())
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let none = |r: &speakers::Room, n: &str| format!("no set of loudspeakers is called '{n}'. {}", if r.sets.is_empty() { "There is none yet: op=speakers_save makes one".into() } else { format!("There are: {}", r.sets.iter().map(|s| &*s.name).collect::<Vec<_>>().join(", ")) });
    match a.op() {
        "speakers" => return Ok(list().into()),
        "speakers_save" => {
            let name = a.need("name")?.trim().to_string();
            let again = a.bool("overwrite") == Some(true);
            keep(app, a, |r| {
                ensure!(again || r.find(&name).is_none(), "a set of loudspeakers is called '{name}' already; overwrite=true changes it");
                let s = asked(a, r.find(&name))?;
                match r.sets.iter_mut().find(|x| x.name == s.name) {
                    Some(x) => *x = s,
                    None => r.sets.push(s),
                }
                Ok(())
            })?;
            return Ok(list().into());
        }
        "speakers_use" => {
            let name = a.need("name")?.trim().to_string();
            keep(app, a, |r| {
                if !name.is_empty() {
                    let s = r.find(&name).with_context(|| none(r, &name))?;
                    ensure!(s.device.is_empty() || pn_audio::Player::devices().iter().any(|d| d.uid == s.device), "the device of '{name}' is not connected");
                }
                r.used = name.clone();
                Ok(())
            })?;
            return Ok(list().into());
        }
        "speakers_remove" => {
            let name = a.need("name")?.trim().to_string();
            keep(app, a, |r| {
                ensure!(r.find(&name).is_some(), "{}", none(r, &name));
                r.sets.retain(|s| s.name != name);
                if r.used == name {
                    r.used.clear()
                }
                Ok(())
            })?;
            return Ok(list().into());
        }
        _ => {}
    }
    let Some(pl) = app.engine.sound.player() else { bail!("there is no audio output") };
    match a.op() {
        "set" => set(app, pl, a)?,
        "signal" => signal(pl.listen(), pl.rate(), a)?,
        _ => {}
    }
    Ok(state(app, pl).into())
}
