//! Control surfaces as a command: what is there, which control does what, learning one, profiles.
use super::*;
use crate::control::{aim, keys};
use crate::control::map::{self, Binding, MODES, Mode};
use crate::control::{Protocol, osc};
use crate::doors::Door;
use std::time::Duration;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "device", title: "Control surfaces", zh: "控制设备", core: false, ro: false, destr: false, idem: false, ops: &["list", "state", "midi_map", "hid_map", "osc_map", "panel_map", "unmap", "learn", "protocol", "page", "remove", "export", "import", "discover", "timecode", "allow", "refuse", "remote_monitor", "stream_out", "console", "calibrate", "video_out"],
            desc: "Control surfaces: MIDI (plain, Mackie Control, HUI), HID (jog wheels, macro pads, game controllers, 3D mice), OSC. No device is opened and no port before the person at this Mac has switched it on (Settings > Connections: control_surfaces, osc); an agent cannot. op=list devices, profiles, what each control does ; state which controls were moved last, OSC addresses that nothing listens to, problems ; midi_map(control, param or command) a control of a MIDI device (midi:X-Touch/cc/1/16, of any device midi:*/cc/1/16; kinds cc, note, pitch, pressure, program with the channel 1 to 16, or the names of a desk: fader/1, knob/1, f/1) ; hid_map(device, control, command or param) (hid:ShuttleXpress/dial, button/3, x, wheel; keys of the keyboard and of macro pads that type keys: hid:keys/f13, hid:keys/ctrl+alt+1, which open no device and work on the page of their profile, where the person's go before the shortcut of the key; anybody else's is refused on a key that has a shortcut) ; osc_map(control = /master/volume, param or command) ; panel_map(device) a grading panel or an edit keyboard of a maker: says what of it can be used ; with learn=true instead of a control: the next control that is moved ; unmap(control) ; learn(stop=true) ends it ; protocol(device, protocol: mcu|hui|midi) ; page(profile, page) the page of the window that a profile holds on ; remove(profile) ; export(profile, path), import(path) ; discover(seconds) OSC programs that are announced on this Mac or, where hosts of the network are allowed, there. param: an address (track:A1.volume; node:12/3.gain[0] is that node alone) or that of what is looked at when the control begins to move, and of all that is chosen with it, as the slider of the Inspector has it: selected.opacity (the chosen clip; a value of sound: the clip of its sound), sound.fade_in, node.exposure (the chosen node), title.size, generator.x, window.softness, transition.x, comp.x (the chosen node of a composition), fx:gaussian_blur.radius (the effect of that kind of the chosen clip; #2: the second one), photo.clarity (a value of photo op=edit, on the Photo page); track:A1.fx:compressor.threshold, track:A1.send:B1.level; strip:3.volume (third strip of the bank). With learn=true an address of a clip, node, title, effect … becomes that. Where what is looked at has no such value, the control does nothing. Texts, colours and settings of the project are refused. A learnt control that says where it stands is mode pickup. command: a tool with args, a command of the interface (cut.split), or a word: play, stop, play_stop, rewind, forward, to_start, to_end, jog, shuttle, bank_left, bank_right, channel_left, channel_right, record. mode: absolute, pickup (no jump), relative (127 = one back), relative_sign, relative_offset, counter, rate (how far it is held), toggle, hold, press. One gesture is one undo step; values go back to MIDI controls that can show them and to OSC. What an agent puts on a control runs in its name. Without a mapping: /pounce/play, /stop, /goto, /timecode, /strip/1/volume, /pan, /mute, /solo, /master/volume. Transport for programs on this Mac: lines on TCP at the port of OSC (play [speed], stop, goto TIME, timecode, state, help). op=timecode(mode, source, device, channel, offset, freewheel): mode=chase follows time code that comes in, source=ltc from a channel of an input device (device: its identifier, audio_record op=devices; default the system's) or source=mtc from a MIDI device; the transport plays where the code is plus offset (frames of the timeline), runs on for freewheel frames (default 15) when it stops coming, then stops ; mode=generate source=mtc sends MIDI time code of the transport to a MIDI device (LTC goes out of a track: the generator ltc) ; mode=off ends both ; without mode: what holds (state locking, locked, freewheel, off) and what goes out. To follow LTC is to open an input: an agent needs the right to record for it. allow(device), refuse(device): the person's answer about an HID device; none is opened before it. remote_monitor(action: start|stop|state|new_code, height?, network?): the viewer with its sound for a browser of the local network, behind a code that the Mac shows; stream_out(action, kind: srt, name?, height?): the programme as an SRT source. Both are switched on (Settings > Connections: streams), begun, ended and given a new code (SRT: passphrase; whoever came with the one before is out) by the person at this Mac alone; an agent reads the state, without code or passphrase. console(device?) the desks that speak Mackie Control or HUI; others are not driven, and it says what is. video_out(id, format?, levels?) the viewer with its sound at the output of a video card (SDI, HDMI): 10 bits, with what the display is told of SDR, PQ or HLG; format: 1080p25, 1080i50, 2160p23.98 as listed, auto (default) as fits the timeline; levels: video (default) or full; action=stop ends it; without id: what is on, plug-ins and devices. A card needs a plug-in, which the person at this Mac allows (action=allow, refuse; id = its file). A LUT for it: color_manage monitor_lut.output. calibrate(action): a display is measured and corrected. start(name, set: quick|standard|fine, surface: viewer|feed, area) shows colours one after the other in the viewer or on the other display, in codes of the project's output (SDR), without a LUT; with the name of one that is kept it goes on ; state which colour is shown, how many are left ; read(xyz=[X, Y, Z] in cd/m² or yxy=[Y, x, y]) what a probe says of the colour that is shown, the next one follows ; read(readings=file) all of them from the file of a measuring program (CGATS, CSV: R, G, B and X, Y, Z or Y, x, y) ; show(patch=3) another colour ; patches(folder) all colours as 16-bit PNG and as lists, for a program or a box that shows them itself ; build(points=33, nits) makes the LUT (in the folder LUTs/Displays) and begins the check: other colours, shown with the LUT ; use(surface: viewer|feed|scopes) sets it as monitor LUT of the project, never in a render ; report(path .pdf|.html|.csv|.json, language) what was wanted and read of every colour, with ΔE2000 ; stop ; list ; remove(name), the person alone. Every reading is kept.",
            schema: || obj(json!({"control": st("Control: midi:X-Touch/cc/1/16, dial, /master/volume."), "device": st("Device, as list names it."), "param": st("Address of a parameter."), "command": st("Tool, command of the interface, or word of the transport."), "args": free("Arguments of the tool."), "mode": en(&MODES.iter().copied().chain(["chase", "generate", "off"]).collect::<Vec<_>>(), "How the control is meant; timecode: chase, generate or off."), "min": num("Value at the lowest place."), "max": num("Value at the highest place."), "step": num("What one step is: share of the whole way; jog: frames."), "profile": st("Profile (default: Controls)."), "page": en(&std::iter::once("all").chain(map::PAGES).collect::<Vec<_>>(), "Page that the profile holds on."), "learn": boolean("The next control that is moved."), "stop": boolean("learn: end it."), "seconds": num("learn: how long it waits; discover: how long it looks."), "protocol": en(&["mcu", "hui", "midi"], "What the device speaks."), "path": st("File (.json)."), "overwrite": boolean("Replace a file that is there."), "source": en(&["ltc", "mtc"], "timecode: LTC of an input, MIDI time code."), "channel": int("timecode: channel of the input that carries LTC, from 1."), "offset": int("timecode: frames of the timeline added to the code."), "freewheel": int("timecode: frames that it runs on without code (default 15)."), "action": en(&["start", "stop", "state", "new_code", "list", "show", "read", "measure", "patches", "build", "use", "report", "remove", "allow", "refuse"], "remote_monitor, stream_out, video_out, calibrate: what is done (default state)."), "id": st("video_out: the output, or the plug-in."), "format": st("video_out: 1080p25, 1080i50 … or auto."), "levels": en(&["video", "full"], "video_out: range of the codes."), "kind": en(&["srt", "ndi"], "stream_out: the protocol."), "name": st("stream_out: the name that programs show; calibrate: of the calibration."), "height": int("remote_monitor, stream_out: lines of the picture at most, 1080 or 720."), "network": boolean("remote_monitor, stream_out: devices of the local network may look (default); false: this Mac alone."), "surface": en(&["viewer", "feed", "scopes"], "calibrate: where colours are shown; use: where the LUT is."), "set": en(&pn_color::calibrate::SETS, "calibrate start: how many colours (53, 165, 777)."), "area": num("calibrate start: hundredths of the picture that a colour fills (default 18)."), "patch": int("calibrate show: the number of a colour, from 1."), "xyz": nums("calibrate read: X, Y, Z in cd/m²."), "yxy": nums("calibrate read: Y in cd/m², x, y."), "readings": st("calibrate read: file of a measuring program."), "points": int("calibrate build: points a side of the LUT: 17, 33 or 65."), "nits": num("calibrate build: light of white in cd/m² (default: all that there is)."), "folder": st("calibrate patches: folder that is made."), "language": en(&["zh", "en"], "calibrate report: language.")})), run }.into(),
    ]
}
const PROFILE: &str = "Controls";
/// The whole name of the control that a call means (a key as the keymap writes it, where it is one).
fn control_of(kind: &str, a: &Value) -> String {
    let control = a["control"].as_str().unwrap_or("").trim();
    let k = kind.trim_end_matches("_map");
    let want = format!("{k}:");
    let whole = match k {
        _ if control.is_empty() || control.starts_with(&want) => control.into(),
        "osc" => format!("osc:{control}"),
        _ => format!("{want}{}/{control}", a["device"].as_str().unwrap_or("*").trim_start_matches(&*want).trim()),
    };
    keys::plain(&whole)
}
/// What the person has put there themselves and a call would change or take: the name of the control, of the profile, of the device. (A control that is learnt is
/// looked at when it is moved.)
pub(crate) fn theirs(app: &App, a: &Value) -> Option<String> {
    let f = app.control.kept().ok()?;
    let s = |k: &str| a[k].as_str().unwrap_or("").trim();
    match a["op"].as_str().unwrap_or("") {
        op @ ("midi_map" | "hid_map" | "osc_map") => f.theirs(&control_of(op, a)).map(|b| b.control.clone()),
        "unmap" => f.profiles.iter().filter(|p| s("profile").is_empty() || p.name == s("profile")).flat_map(|p| &p.bindings).find(|b| b.own() && b.control == keys::plain(s("control"))).map(|b| b.control.clone()),
        "remove" | "page" => {
            let name = if s("profile").is_empty() { PROFILE } else { s("profile") };
            f.profiles.iter().find(|p| p.name == name && p.bindings.iter().any(Binding::own)).map(|p| p.name.clone())
        }
        "protocol" => {
            let d = s("device").trim_start_matches("midi:");
            (f.protocols.contains_key(d) && !f.protocols_by.contains_key(d)).then(|| d.to_string())
        }
        _ => None,
    }
}
fn binding(app: &App, a: &Args, c: &Ctx) -> Result<Binding> {
    let kind = a.op();
    let control = a.str("control").unwrap_or("").trim();
    let want = format!("{}:", kind.trim_end_matches("_map"));
    let other = ["midi:", "hid:", "osc:"].iter().any(|k| *k != want && control.starts_with(k));
    ensure!(!other, "{kind} is for controls of {want}, not '{control}'");
    let control = control_of(kind, a.raw());
    Ok(Binding {
        control,
        param: a.str("param").unwrap_or("").trim().into(),
        command: a.str("command").unwrap_or("").trim().into(),
        args: a.get("args").cloned().unwrap_or_default(),
        mode: a.str("mode").map(Mode::parse).transpose()?.unwrap_or_default(),
        min: a.f64("min"),
        max: a.f64("max"),
        step: a.f64("step"),
        factors: false,
        by: crate::doors::maker(app, c),
        means: a.get("args").map(|x| crate::meant::of(app, a.str("command").unwrap_or("").trim(), x)).unwrap_or_default(),
    })
}
/// What a profile that is imported has of keys that something else keeps: what a file brings is nobody's (`File::read_profile`), so the keymap keeps a key
/// that has a command, and a key that a profile of the person's has on the same page is that one's. Said key by key; nothing where nothing is so.
fn imported_keys(app: &App, f: &map::File, p: &map::Profile) -> serde_json::Map<String, Value> {
    let mut o = serde_json::Map::new();
    let all: Vec<&Binding> = p.bindings.iter().filter(|b| keys::is_key(&b.control)).collect();
    if all.is_empty() {
        return o;
    }
    let keymap = app.control.keymap(app);
    let mut kept = vec![];
    for b in all {
        let key = &b.control[keys::DEVICE.len() + 1..];
        let has = keymap.as_ref().ok().and_then(|k| k.get(key));
        let theirs = f.profiles.iter().filter(|q| q.page.is_empty() || p.page.is_empty() || q.page == p.page).find(|q| q.bindings.iter().any(|x| x.own() && x.control == b.control));
        let mut one = match (has, theirs) {
            (_, Some(q)) => json!({"key": key, "yours_first": q.name, "note": format!("{key} is of your profile '{}' on {}: it goes first", q.name, if q.page.is_empty() { "every page" } else { q.page.as_str() })}),
            (Some(_), None) => match keys::said(key, has, b) {
                Some(v) => v,
                None => continue,
            },
            (None, None) => continue,
        };
        one["key"] = json!(key);
        kept.push(one)
    }
    if !kept.is_empty() {
        o.insert("keys".into(), json!(kept));
    }
    if let Err(e) = keymap {
        o.insert("keymap".into(), json!(format!("{e:#}: which of its keys the keymap keeps is not said")));
    }
    o
}
/// The page that a profile holds on; every page is none.
fn page<'a>(a: &'a Args) -> Option<&'a str> {
    a.str("page").map(|p| if p == "all" { "" } else { p })
}
fn shown(f: &map::File) -> Value {
    json!(f.profiles.iter().map(|p| json!({"profile": p.name, "page": if p.page.is_empty() { json!("all") } else { json!(p.page) }, "controls": p.bindings.iter().map(|b| serde_json::to_value(map::Binding { means: Default::default(), ..b.clone() }).unwrap_or_default()).collect::<Vec<_>>()})).collect::<Vec<_>>())
}
/// What the keymap says of the keys that profiles have: what a key of the person's does instead, or that the command of the keymap stands.
fn with_keys(app: &App, f: &map::File, mut v: Value) -> Value {
    let Ok(k) = app.control.keymap(app) else { return v };
    for (p, o) in f.profiles.iter().zip(v.as_array_mut().into_iter().flatten()) {
        for (b, c) in p.bindings.iter().zip(o["controls"].as_array_mut().into_iter().flatten()) {
            let said = b.control.strip_prefix("hid:keys/").and_then(|key| keys::said(key, k.get(key), b));
            if let (Some(Value::Object(x)), Some(c)) = (said, c.as_object_mut()) {
                c.extend(x)
            }
        }
    }
    v
}
fn on(app: &App) -> Value {
    json!({"control_surfaces": app.doors.open(Door::Surfaces), "osc": app.doors.open(Door::Osc)})
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let s = &app.control;
    let profile = a.str("profile").map(str::trim).filter(|p| !p.is_empty()).unwrap_or(PROFILE);
    ensure!(profile.chars().count() <= 60, "the name of a profile has up to 60 letters");
    Ok(match a.op() {
        "list" => {
            let f = s.kept()?;
            let mut o = s.state();
            for k in ["moved", "unknown_addresses", "learnt", "learning"] {
                o.as_object_mut().map(|m| m.shift_remove(k));
            }
            o["on"] = on(app);
            o["protocols"] = json!(f.protocols);
            o["profiles"] = with_keys(app, &f, shown(&f));
            o
        }
        "state" => {
            let mut o = s.state();
            o["on"] = on(app);
            o
        }
        // what a desk is driven by here, and that nothing else is
        "calibrate" => super::calibrate::run(app, c, a)?,
        "console" => {
            let want = a.str("device").map(|d| d.trim().trim_start_matches("midi:").to_string());
            let o = s.state();
            let named = |d: &&Value| want.as_ref().is_none_or(|w| d["device"].as_str().is_some_and(|n| n.trim_start_matches("midi:").eq_ignore_ascii_case(w)));
            let speaks: Vec<&Value> = o["devices"].as_array().into_iter().flatten().filter(named).filter(|d| d["protocol"] == "mcu" || d["protocol"] == "hui").collect();
            ensure!(!speaks.is_empty(), "consoles and accelerators with a protocol of their own are not supported{}. A desk that speaks Mackie Control or HUI is driven with its faders, keys and displays: device(op=protocol, protocol=mcu); one that sends MIDI or OSC is mapped control by control", want.as_ref().map_or(String::new(), |w| format!(" ('{w}' speaks neither Mackie Control nor HUI)")));
            json!({"consoles": speaks})
        }
        // dedicated panels: their makers' protocols are not published, so what they send as any device does is all that there is
        "panel_map" => {
            let want = a.need("device")?.trim().to_string();
            let plain = |n: &str| n.trim_start_matches("midi:").trim_start_matches("hid:").trim().to_lowercase();
            let o = s.state();
            let there = o["devices"].as_array().into_iter().flatten().find(|d| ["device", "name"].iter().any(|k| d[*k].as_str().is_some_and(|n| plain(n) == plain(&want))));
            // (one that was said to speak something speaks it, also when it is not connected)
            let kept = s.kept().ok().and_then(|f| f.protocols.iter().find(|p| plain(p.0) == plain(&want)).map(|p| json!(p.1)));
            let speaks = there.map(|d| d["protocol"].clone()).filter(|p| p.is_string()).or(kept).unwrap_or_default();
            match speaks.as_str() {
                Some(p @ ("mcu" | "hui")) => bail!("{want} speaks {}, which Pounce knows: its faders, keys and displays are driven (device op=console), and nothing has to be mapped. Single controls are mapped with midi_map", if p == "mcu" { "Mackie Control" } else { "HUI" }),
                _ if there.is_none() => bail!("no device '{want}' is connected, or Pounce may not look for it: device(op=list) says which are. One that speaks a protocol of its maker is not driven; the keys and knobs that a device sends as HID or MIDI are mapped with hid_map and midi_map"),
                _ => bail!("{want} speaks a protocol of its maker that Pounce does not know: its wheels, displays and lamps are not driven. The keys and knobs that it sends as HID or MIDI are mapped with hid_map and midi_map"),
            }
        }
        op @ ("midi_map" | "hid_map" | "osc_map") => {
            let mut b = binding(app, a, c)?;
            let learn = a.bool("learn") == Some(true);
            ensure!(learn != !b.control.is_empty(), "either control, or learn=true: the next one that is moved");
            let seq = app.project().active().cloned();
            let meant = map::looked_at(seq.as_deref(), &b.param);
            // (what cannot be moved is refused now, and not when the control is moved)
            if !b.param.is_empty() && !b.param.starts_with("strip:") {
                aim::teachable_there(app, &b.param)?
            }
            if learn {
                // (whoever teaches it: the value of what is worked on, not of the one object that it is now)
                b.param = meant;
                let door = if op == "osc_map" { Door::Osc } else { Door::Surfaces };
                // (the person's keys come to the window whatever is switched on: a key is learnt there without a switch, a device only through its own)
                let hears_keys = b.by_hand();
                let keys = hears_keys && op != "osc_map" && !app.doors.open(door);
                if !keys {
                    app.through(door)?;
                }
                // everything else about it is right
                let mut x = b.clone();
                x.control = if op == "osc_map" { "osc:/x".into() } else { "midi:*/cc/1/1".into() };
                x.check()?;
                let t = a.f64("seconds").unwrap_or(20.0);
                ensure!((1.0..=120.0).contains(&t), "seconds: 1 to 120");
                let param = b.param.clone();
                s.learn(b, profile, page(a).unwrap_or(""), Duration::from_secs_f64(t), op == "osc_map", a.str("mode").is_some());
                let note = match (keys, hears_keys) {
                    (true, _) => "the next key that is pressed in the window gets it (Control surfaces are off: no device is heard); device(op=state) says which one it was",
                    (_, true) => "the next control that is moved, or key that is pressed in the window, gets it; device(op=state) says which one it was",
                    _ => "the next control that is moved gets it; device(op=state) says which one it was",
                };
                let mut o = json!({"learning": true, "seconds": t, "note": note});
                if !param.is_empty() {
                    o["param"] = json!(param)
                }
                return Ok(o.into());
            }
            b.check()?;
            // a key that has a command is the person's to give to something else
            let said = match b.control.strip_prefix("hid:keys/") {
                Some(key) => {
                    let has = match s.keymap(app) {
                        Ok(k) => k.get(key).cloned(),
                        Err(e) if !b.own() => return Err(e),
                        Err(_) => None,
                    };
                    if let Some(h) = has.as_ref().filter(|_| !b.own()) {
                        bail!("{key} is the shortcut of {} ({}, {}): only the person puts something else on a key that has a command. Keys without one are had (prefs op=keymap_get says which keys the commands have). Nothing was changed", h.en, h.id, h.zh)
                    }
                    keys::said(key, has.as_ref(), &b)
                }
                None => None,
            };
            s.bind(b.clone(), profile, page(a))?;
            // what it would move now, if it can be said
            let mut o = json!({"mapped": map::Binding { means: Default::default(), ..b.clone() }, "profile": profile});
            if let Some(Value::Object(x)) = said {
                o.as_object_mut().map(|m| m.extend(x));
            }
            if meant != b.param && !aim::is_strip(&meant) {
                o["means"] = json!(format!("that one alone, also while another one is looked at, and only in this project; {meant} is that of whichever is looked at"))
            }
            if b.by.starts_with("agent:") && !b.command.is_empty() {
                o["runs_as"] = json!(crate::activity::shown(&b.by))
            }
            if !b.own() && s.by_itself(&b.control) {
                o["note"] = json!("this control works without a mapping, and goes on as it does: only what the person at this Mac puts there takes its place")
            }
            o
        }
        "unmap" => {
            let x = keys::plain(a.need("control")?.trim());
            let n = s.change(|f| {
                let mut n = 0;
                for p in f.profiles.iter_mut().filter(|p| a.str("profile").is_none_or(|x| p.name == x)) {
                    let k = p.bindings.len();
                    p.bindings.retain(|b| b.control != x);
                    n += k - p.bindings.len()
                }
                ensure!(n > 0, "nothing is on '{x}'; device(op=list) shows what is");
                Ok(n)
            })?;
            json!({"removed": n})
        }
        "learn" => {
            ensure!(a.bool("stop") == Some(true), "learn: stop=true ends it; midi_map, hid_map and osc_map with learn=true begin it");
            json!({"learning": false, "was": s.forget_learn()})
        }
        "protocol" => {
            let d = a.need("device")?.trim().trim_start_matches("midi:").to_string();
            ensure!(!d.is_empty() && !d.starts_with("hid:") && !d.starts_with("osc"), "a protocol is of a MIDI device");
            let p = a.need("protocol")?.to_string();
            Protocol::parse(&p)?;
            s.change(|f| {
                if p == "midi" { f.protocols.remove(&d); } else { f.protocols.insert(d.clone(), p.clone()); }
                let by = crate::doors::maker(app, c);
                if p == "midi" || by == "person" { f.protocols_by.remove(&d); } else { f.protocols_by.insert(d.clone(), by); }
                Ok(())
            })?;
            json!({"device": d, "protocol": p})
        }
        "page" => {
            let page = page(a).unwrap_or("").to_string();
            s.change(|f| {
                let p = f.profiles.iter_mut().find(|p| p.name == profile).with_context(|| format!("there is no profile '{profile}'"))?;
                p.page = page.clone();
                Ok(())
            })?;
            json!({"profile": profile, "page": if page.is_empty() { json!("all") } else { json!(page) }})
        }
        "remove" => {
            let name = a.need("profile")?.trim();
            let p = s.change(|f| {
                let i = f.profiles.iter().position(|p| p.name == name).with_context(|| format!("there is no profile '{name}'"))?;
                Ok(f.profiles.remove(i))
            })?;
            json!({"removed": name, "back": p})
        }
        "export" => {
            let f = s.kept()?;
            let p = f.profiles.iter().find(|p| p.name == profile).with_context(|| format!("there is no profile '{profile}'"))?;
            let path = abs_path(a.need("path")?);
            crate::files::put(app, a, &path, &map::File::write_profile(p))?;
            json!({"exported": path, "controls": p.bindings.len()})
        }
        "import" => {
            let path = abs_path(a.need("path")?);
            let b = match pn_base::bounded::read(&path, 4 << 20) {
                Err(e) if e.kind() == std::io::ErrorKind::FileTooLarge => bail!("{} is too large for a profile", path.display()),
                r => r.with_context(|| format!("{} cannot be read", path.display()))?,
            };
            let mut p = map::File::read_profile(&b, &crate::doors::maker(app, c)).with_context(|| path.display().to_string())?;
            let n = p.bindings.len();
            let keys = imported_keys(app, &s.kept()?, &p);
            let name = s.change(|f| {
                let base = p.name.trim().to_string();
                let mut name = base.clone();
                for k in 2.. {
                    if !f.profiles.iter().any(|x| x.name == name) {
                        break;
                    }
                    name = format!("{base} {k}")
                }
                p.name = name.clone();
                f.profiles.push(p);
                Ok(name)
            })?;
            let mut o = json!({"imported": name, "controls": n});
            if let Some(m) = o.as_object_mut() {
                m.extend(keys)
            }
            o
        }
        "timecode" => timecode(app, c, a)?,
        op @ ("remote_monitor" | "stream_out") => live(app, c, a, op)?,
        "video_out" => super::video_out::run(app, c, a)?,
        op @ ("allow" | "refuse") => {
            ensure!(crate::doors::person(app, c), "only the person at this Mac says which device is opened: in the window, when it is there for the first time, or in Settings, Control surfaces. Nothing was done");
            json!({"device": s.allow(a.need("device")?.trim(), op == "allow")?, "opened": op == "allow"})
        }
        _ => {
            app.through(Door::Osc)?;
            let t = a.f64("seconds").unwrap_or(2.0);
            ensure!((0.2..=10.0).contains(&t), "seconds: 0.2 to 10");
            let net = app.control.on_network();
            let reach = if net { sys::bonjour::Reach::Network } else { sys::bonjour::Reach::ThisMac };
            let stop = std::sync::atomic::AtomicBool::new(false);
            let found = sys::bonjour::browse("_osc._udp", reach, Duration::from_secs_f64(t), &stop);
            json!({"found": found.iter().map(|f| json!({"name": f.name, "host": f.host, "port": f.port})).collect::<Vec<_>>(), "looked": if net { "on the network" } else { "on this Mac" }})
        }
    }
    .into())
}
/// Time code: chasing what comes in, sending MIDI time code (aud-chase).
fn timecode(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    let e = &app.engine;
    let pb = e.playback.clone();
    let device = a.str("device").unwrap_or("").trim().trim_start_matches("midi:").to_string();
    let source = a.str("source");
    // the MIDI devices that are there, and what they do
    let ports = || app.control.midi_port().and_then(|w| w.upgrade()).map(|m| m.devices()).unwrap_or_default();
    let named = |sends: bool| -> Result<()> {
        app.through(Door::Surfaces)?;
        let all = ports();
        let ok = |d: &pn_audio::device::midi::Device| if sends { d.sends } else { d.receives };
        ensure!(!device.is_empty(), "device is required: a MIDI device that {}; there are: {}", if sends { "sends" } else { "takes MIDI" }, names(&all, sends));
        ensure!(all.iter().any(|d| d.name == device && ok(d)), "there is no MIDI device '{device}' that {}; there are: {}", if sends { "sends" } else { "takes MIDI" }, names(&all, sends));
        Ok(())
    };
    match a.str("mode") {
        None => ensure!(source.is_none() && a.get("device").is_none(), "mode is required with source or device: chase, generate or off"),
        Some("off") => {
            e.chase.stop();
            e.chase.stop_sending();
        }
        Some("chase") => {
            let s = pn_engine::chase::Settings { channel: a.u32("channel").unwrap_or(1), offset: a.i64("offset").unwrap_or(0), freewheel: a.f64("freewheel").unwrap_or(15.0) };
            match source.unwrap_or("ltc") {
                "mtc" => {
                    ensure!(a.get("channel").is_none(), "channel is of LTC; MIDI time code comes from a device");
                    named(true)?;
                    e.chase.start_mtc(pb, &s, &device)?
                }
                _ => {
                    let fake = e.voice.fake();
                    ensure!(fake.is_some() || !e.sound.is_silent(), "sound devices are not used here (POUNCE_AUDIO=null): no input to read LTC from");
                    super::record::microphone(app, c)?;
                    e.chase.start(pb, &s, &device, fake)?;
                    e.chase.opened_by(crate::doors::maker(app, c).strip_prefix("agent:").unwrap_or(""))
                }
            }
        }
        Some(m) if m != "generate" => bail!("mode of timecode: chase, generate or off, not '{m}'"),
        Some(_) => {
            ensure!(source.unwrap_or("mtc") == "mtc", "LTC goes out of a track of sound: place the generator ltc on one (place source kind=generator, generator=ltc) and route it to the output that carries it");
            ensure!(a.get("channel").is_none() && a.get("offset").is_none() && a.get("freewheel").is_none(), "channel, offset and freewheel are of a chase");
            named(false)?;
            let port = app.control.midi_port().context("MIDI devices are closed")?;
            let to = device.clone();
            e.chase.send_mtc(pb, &device, Box::new(move |b: &[u8]| port.upgrade().is_some_and(|m| m.send(&to, b))))?
        }
    }
    let seq = e.playback.sequence();
    let chase = e.chase.seen().map(|s| {
        let mut o = json!(s);
        if let (Some(f), Some(q)) = (s.frame, &seq) {
            let words = if q.rate.nominal() > 30 { pn_audio::ltc::halved(q.rate) } else { q.rate };
            o["timecode"] = json!(pn_audio::ltc::Word::of(f.floor() as i64, words, q.drop_frame).label())
        }
        o
    });
    Ok(json!({"chase": chase, "generate": e.chase.sent()}))
}
fn names(all: &[pn_audio::device::midi::Device], sends: bool) -> String {
    let v: Vec<&str> = all.iter().filter(|d| if sends { d.sends } else { d.receives }).map(|d| d.name.as_str()).collect();
    if v.is_empty() { "none (MIDI devices are listed while control surfaces are on)".into() } else { v.join(", ") }
}
impl App {
    /// The ports of OSC as the settings say: the port, and who of the network may send.
    pub fn follow_surfaces(&self, port: u16, hosts: &str) -> Result<()> {
        let place = osc::Place::parse(port, hosts)?;
        self.control.follow(self, &place, |_| true);
        Ok(())
    }
}
/// The picture for people elsewhere: begun and ended by the person alone, read by everybody, its code by the person alone.
fn live(app: &App, c: &Ctx, a: &Args, op: &str) -> Result<Value> {
    use pn_engine::live::{HEIGHTS, Kind, Plan};
    let kind = if op == "remote_monitor" { Kind::Monitor } else { Kind::Srt };
    if kind == Kind::Srt {
        let k = a.str("kind").unwrap_or("srt");
        ensure!(k != "ndi", "NDI is not in Pounce: it is had only through the SDK of its maker. SRT is (kind=srt): OBS, vMix, VLC and ffmpeg take it. Nothing was started");
        ensure!(k == "srt", "kind: srt");
    }
    let live = &app.engine.live;
    let person = crate::doors::person(app, c);
    match a.str("action").unwrap_or("state") {
        "start" => {
            app.through(Door::Streams)?;
            ensure!(person, "only the person at this Mac shows the viewer to others, in the window, each time; an agent cannot, nor ask for it. Nothing was started");
            let height = a.f64("height").unwrap_or(1080.0);
            let height = HEIGHTS.into_iter().find(|h| *h as f64 == height).with_context(|| format!("height: {}", HEIGHTS.map(|h| h.to_string()).join(" or ")))?;
            let name = pn_base::plain::name(a.str("name").unwrap_or("Pounce"), 60);
            live.start(kind, Plan { height, network: a.bool("network").unwrap_or(true), port: 0, name: if name.is_empty() { "Pounce".into() } else { name } })?
        }
        "stop" => {
            ensure!(person, "it was begun by the person at this Mac: it is theirs to end, in the window. Nothing was done");
            live.stop(Some(kind));
        }
        "new_code" => {
            ensure!(person, "only the person at this Mac sees the code, and makes another one. Nothing was done");
            live.new_code(kind)?
        }
        "state" => {}
        x => bail!("action: start, stop, state or new_code, not {x}"),
    }
    let mut all = vec![];
    for s in live.status().into_iter().filter(|s| s.kind == kind) {
        let mut v = serde_json::to_value(&s)?;
        if !person {
            // (a code and a passphrase are for the eyes of the person, who gives them to whom they like)
            v.as_object_mut().map(|o| o.shift_remove("code"));
            v["urls"] = json!(s.urls.iter().map(|u| u.split("&passphrase=").next().unwrap_or("").to_string()).collect::<Vec<_>>());
        }
        all.push(v)
    }
    Ok(json!({"on": app.doors.open(Door::Streams), "streams": all}))
}
