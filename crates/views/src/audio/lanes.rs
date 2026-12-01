//! Automation: lanes for the timeline (one per animated parameter of a track) and writing it while playing (Touch, Latch, Write).
//!
//! The timeline draws: `lanes(s, track)` gives the curves, `Lane::pos` / `Lane::value` map values to a height, `set_key`, `move_key`,
//! `remove_key` change them through commands; keyframes are the objects `Obj::Key(lane.addr, t)` like everywhere else.
use super::*;
use crate::params::param_name;
use pn_ui::prelude::{EditPhase, Scale};
use serde_json::{Value, json};

/// Height of a lane under its track (4.8).
pub const HEIGHT: f32 = 48.0;

pub struct Lane {
    /// Track, 0 = main.
    pub strip: Id,
    /// "track:A1".
    pub target: String,
    /// "track:A1.volume", the address of the parameter (for `Obj::Param`, `Obj::Key`).
    pub addr: String,
    pub param: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub keys: Vec<Keyframe>,
    pub lo: f32,
    pub hi: f32,
    pub scale: Scale,
    def: &'static ParamDef,
    set: ParamSet,
}
impl Lane {
    /// Value at a timeline time, the line between keyframes as it is heard.
    pub fn at(&self, t: Time) -> f32 {
        self.set.float(schemas::track_audio(), self.param, t)
    }
    /// 0 (bottom) to 1 (top).
    pub fn pos(&self, v: f32) -> f32 {
        self.scale.to_unit(v, self.lo, self.hi).clamp(0.0, 1.0)
    }
    pub fn value(&self, pos: f32) -> f32 {
        self.scale.from_unit(pos.clamp(0.0, 1.0), self.lo, self.hi).clamp(self.def.min, self.def.max)
    }
    /// "−6.0 dB"
    pub fn text(&self, v: f32) -> String {
        if self.param == "pan" { strip::pan_text(v) } else { format!("{} {}", db_text(v, 1), self.unit).trim_end().to_string() }
    }
}
fn scale_of(d: &ParamDef) -> Scale {
    match (d.id, d.unit) {
        ("volume", _) => Scale::Fader,
        (_, "Hz") => Scale::Log,
        _ => Scale::Linear,
    }
}
/// Lanes of a track (0 = main): animated parameters in the order of the schema and those that were asked for.
pub fn lanes(s: &Session, id: Id) -> Vec<Lane> {
    let Some(q) = s.seq() else { return vec![] };
    let Some(st) = strip(q, id) else { return vec![] };
    let target = strip_addr(s, id);
    let shown = s.audio.shown.get(&id);
    schemas::track_audio()
        .defs
        .iter()
        .filter(|d| st.set.animated(d.id) || shown.is_some_and(|v| v.contains(&d.id)))
        .map(|d| Lane {
            strip: id,
            addr: format!("{target}.{}", d.id),
            target: target.clone(),
            param: d.id,
            name: param_name(d),
            unit: d.unit,
            keys: st.set.keys(d.id).map(|k| k.to_vec()).unwrap_or_default(),
            lo: if d.id == "volume" { pn_ui::core::value::FADER_MIN } else { d.smin },
            hi: d.smax,
            scale: scale_of(d),
            def: d,
            set: st.set.clone(),
        })
        .collect()
}
/// Show the lane of a parameter although it has no keyframes yet, or hide it again.
pub fn show(s: &mut Session, id: Id, param: &'static str, on: bool) {
    let v = s.audio.shown.entry(id).or_default();
    v.retain(|p| *p != param);
    if on {
        v.push(param);
    }
}
/// A keyframe at a timeline time: new, or a new value for the one there. One undo step per gesture.
pub fn set_key(s: &mut Session, ui: &mut Ui, phase: EditPhase, l: &Lane, t: Time, v: f32) {
    let label = format!("{} · {}", l.name, l.target);
    s.set(ui, phase, &label, "keyframe", json!({"op": "add", "target": l.target, "param": l.param, "at": t.secs(), "v": v}));
}
pub fn move_key(s: &mut Session, ui: &mut Ui, phase: EditPhase, l: &Lane, from: Time, to: Time, v: f32) {
    let label = format!("{} · {}", l.name, l.target);
    let mut keys = l.keys.clone();
    let tol = Time(s.rate().frame_dur().0 / 2);
    if let Some(k) = keys.iter_mut().find(|k| (k.t - from).abs() <= tol) {
        k.t = to;
        k.v[0] = v;
    }
    s.set(ui, phase, &label, "param_set", json!({"target": l.target, "values": {l.param: keys_json(l.param, &keys, l.set.around(l.param))}}));
}
pub fn remove_key(s: &mut Session, ui: &mut Ui, l: &Lane, t: Time) {
    s.run(ui, "keyframe", json!({"op": "remove", "target": l.target, "param": l.param, "at": t.secs()}));
}
/// Keyframes of a parameter of a track as the commands take them.
pub fn keys_json(param: &str, keys: &[Keyframe], around: Around) -> Value {
    let mut v = keys.to_vec();
    v.sort_by_key(|k| k.t);
    schemas::track_audio().def(param).map_or(Value::Null, |d| pn_model::params::keys_view(d, &v, around))
}

// ------------------------------------------------------------------ writing
/// Ramp back to the old curve after a touch.
pub const RAMP: f64 = 0.1;
#[derive(Clone, Debug)]
struct Pass {
    param: &'static str,
    /// Curve before the pass.
    old: Vec<Keyframe>,
    /// Value without keyframes.
    base: f32,
    samples: Vec<(f64, f32)>,
    /// The fader is held.
    down: bool,
    latched: bool,
    /// Step of the history that holds the pass so far.
    serial: u64,
}
/// Automation being written.
#[derive(Default)]
pub struct Writer {
    passes: HashMap<Id, Pass>,
    /// Trims that go on: (time, change).
    trims: HashMap<Id, Vec<(f64, f32)>>,
    /// Moves of every other control, by target and parameters.
    rides: HashMap<String, Ride>,
    playing: bool,
}
/// Controls of one thing of a strip (pan, a band of the equaliser, a send, an effect) that are moved while it plays.
struct Ride {
    target: String,
    mode: Mode,
    /// Parameter, its value before the hand came, and what it was at which time (changes in trim).
    moves: Vec<(String, f32, Vec<(f64, f32)>)>,
    down: bool,
    label: String,
    /// Step of the history that holds the pass so far.
    serial: u64,
}
impl Ride {
    /// The command that writes it; `held`: it goes on.
    fn write(&self, held: bool, mode: Mode, end: Option<f64>) -> Vec<Value> {
        self.moves
            .iter()
            .map(|(param, _, samples)| {
                let mut points: Vec<[f64; 2]> = samples.iter().map(|p| [p.0, p.1 as f64]).collect();
                if let (Some(t), Some(l)) = (end, points.last().copied()) {
                    if t > l[0] {
                        points.push([t, l[1]])
                    }
                }
                json!({"op": "write", "target": self.target, "param": param, "mode": mode.id(), "held": held, "points": points})
            })
            .collect()
    }
    /// What latches and writes stays until playback stops.
    fn stays(&self) -> bool {
        matches!(self.mode, Mode::Latch | Mode::Write)
    }
}
impl Writer {
    pub fn writing(&self, id: Id) -> bool {
        self.trims.contains_key(&id) || self.passes.get(&id).is_some_and(|p| p.down || p.latched)
    }
    fn begin(&mut self, s: &Session, ui: &mut Ui, id: Id, param: &'static str) -> bool {
        let Some(q) = s.seq() else { return false };
        let Some(st) = strip(q, id) else { return false };
        // what is written over could not be what they repeat
        if !st.set.around(param).stays() {
            ui.say(tr("audio.repeats").text);
            return false;
        }
        let t = s.f.t.secs();
        let base = st.set.float(schemas::track_audio(), param, s.f.t);
        self.passes.entry(id).or_insert_with(|| Pass {
            param,
            old: st.set.keys(param).map(|k| k.to_vec()).unwrap_or_default(),
            base,
            samples: vec![(t, base)],
            down: false,
            latched: false,
            serial: 0,
        });
        true
    }
    /// A step of a fader during playback in a writing mode; `latch` = the value stays after the release.
    pub fn move_to(&mut self, s: &mut Session, ui: &mut Ui, id: Id, param: &'static str, v: f32, phase: EditPhase, latch: bool) {
        if !self.begin(s, ui, id, param) {
            return;
        }
        let t = s.f.t.secs();
        let Some(p) = self.passes.get_mut(&id) else { return };
        let (target, label) = (strip_addr(s, id), label_of(p.param, s, id));
        if phase == EditPhase::Cancel {
            let _ = s.drag(phase, &label, "param_set", json!({}));
            if !p.latched {
                self.passes.remove(&id);
            }
            return;
        }
        p.samples.push((t, v));
        p.down = !phase.finishes();
        p.latched |= latch;
        // what has been written so far is heard at once and is one step with the rest of the gesture
        let keys = punch(&p.old, &p.samples, p.base, phase.finishes() && !latch);
        s.set(ui, phase, &label, "param_set", json!({"target": target, "values": {p.param: keys_json(p.param, &keys, Around::STAY)}}));
        p.serial = s.app.engine.doc.position().1;
        if phase.finishes() && !latch {
            self.passes.remove(&id);
        }
    }
    /// Moves what is there up and down.
    pub fn trim_to(&mut self, s: &mut Session, ui: &mut Ui, id: Id, param: &'static str, delta: f32, phase: EditPhase) {
        let t = s.f.t.secs();
        if phase.starts() {
            self.trims.insert(id, vec![(t, 0.0)]);
        }
        let label = label_of(param, s, id);
        let target = strip_addr(s, id);
        let Some(v) = self.trims.get_mut(&id) else { return };
        if phase == EditPhase::Cancel {
            let _ = s.drag(phase, &label, "audio_automation", json!({}));
            self.trims.remove(&id);
            return;
        }
        v.push((t, delta));
        let points: Vec<[f64; 2]> = v.iter().map(|p| [p.0, p.1 as f64]).collect();
        s.set(ui, phase, &label, "audio_automation", json!({"op": "write", "target": target, "param": param, "mode": "trim", "held": !phase.finishes(), "points": points}));
        if phase.finishes() {
            self.trims.remove(&id);
        }
    }
    /// Moves of it go on.
    pub fn riding(&self, key: &str) -> bool {
        self.rides.contains_key(key)
    }
    /// A step of controls that are moved while it plays; `now` are their values before the hand came.
    fn ride(&mut self, s: &mut Session, ui: &mut Ui, key: &str, target: &str, mode: Mode, values: &[(String, f32, f32)], phase: EditPhase, label: &str) {
        let t = s.f.t.secs();
        if phase.starts() || !self.rides.contains_key(key) {
            let moves = values.iter().map(|v| (v.0.clone(), v.2, vec![])).collect();
            self.rides.insert(key.to_string(), Ride { target: target.into(), mode, moves, down: true, label: label.into(), serial: 0 });
        }
        if phase == EditPhase::Cancel {
            let _ = s.drag(phase, label, "audio_automation", json!({}));
            self.rides.remove(key);
            return;
        }
        let Some(r) = self.rides.get_mut(key) else { return };
        for (m, (_, v, _)) in r.moves.iter_mut().zip(values) {
            let v = if r.mode == Mode::Trim { *v - m.1 } else { *v };
            // looping or jumping back starts again: the latest pass wins
            if m.2.last().is_some_and(|l| l.0 > t) {
                m.2.clear()
            }
            m.2.push((t, v))
        }
        r.down = !phase.finishes();
        let (mode, held) = (r.mode, r.down || r.stays());
        let ops = r.write(held, mode, None);
        Self::set(s, ui, phase, label, ops);
        let Some(r) = self.rides.get_mut(key) else { return };
        r.serial = s.app.engine.doc.position().1;
        if phase.finishes() && !r.stays() {
            self.rides.remove(key);
        }
    }
    fn set(s: &mut Session, ui: &mut Ui, phase: EditPhase, label: &str, ops: Vec<Value>) {
        match ops.len() {
            1 => s.set_now(ui, phase, label, "audio_automation", ops.into_iter().next().unwrap_or_default()),
            _ => s.set_now(ui, phase, label, "batch", json!({"ops": ops.into_iter().map(|a| json!({"tool": "audio_automation", "args": a})).collect::<Vec<_>>()})),
        }
    }
    /// A switch that is pressed while it plays (mute): on from there, or off.
    pub fn tap(&mut self, s: &mut Session, ui: &mut Ui, target: &str, param: &str, v: f32, mode: Mode, label: &str) {
        let t = s.f.t.secs();
        let key = format!("{target}|{param}");
        let r = self.rides.entry(key.clone()).or_insert_with(|| Ride { target: target.into(), mode, moves: vec![(param.into(), 0.0, vec![])], down: false, label: label.into(), serial: 0 });
        if r.moves[0].2.last().is_some_and(|l| l.0 > t) {
            r.moves[0].2.clear()
        }
        r.moves[0].2.push((t, v));
        let ops = r.write(false, Mode::Latch, None);
        s.run(ui, "audio_automation", { let mut a = ops.into_iter().next().unwrap_or_default(); a["label"] = json!(label); a["merge"] = json!(true); a });
        if let Some(r) = self.rides.get_mut(&key) {
            r.serial = s.app.engine.doc.position().1
        }
        // what a switch did ends with the playing: there the pass is written once more, from where it began
    }
    /// The end of the pass of a control that latches: the old curve goes on behind it, one step with what was written.
    fn end_rides(&mut self, s: &mut Session, ui: &mut Ui, at: f64) {
        let mut keys: Vec<String> = self.rides.iter().filter(|r| !r.1.down).map(|r| r.0.clone()).collect();
        keys.sort();
        for key in keys {
            let Some(r) = self.rides.remove(&key) else { continue };
            if r.moves.iter().all(|m| m.2.is_empty()) {
                continue;
            }
            take_back(s, r.serial);
            // (where playback stopped it goes back to what was there, as the fader does)
            let ops = r.write(false, Mode::Touch, Some(at));
            let label = r.label.clone();
            match ops.len() {
                1 => {
                    let mut a = ops.into_iter().next().unwrap_or_default();
                    a["label"] = json!(label);
                    s.run(ui, "audio_automation", a);
                }
                _ => {
                    s.run(ui, "batch", json!({"ops": ops.into_iter().map(|a| json!({"tool": "audio_automation", "args": a})).collect::<Vec<_>>(), "label": label}));
                }
            }
        }
    }
    /// The end of a latched pass: the old curve goes on behind it. One step together with the pass.
    fn commit(&mut self, s: &mut Session, ui: &mut Ui, id: Id, at: f64) {
        let Some(mut p) = self.passes.remove(&id) else { return };
        let v = p.samples.last().map_or(p.base, |x| x.1);
        p.samples.push((at, v));
        let (target, label) = (strip_addr(s, id), label_of(p.param, s, id));
        let keys = punch(&p.old, &p.samples, p.base, true);
        take_back(s, p.serial);
        s.run(ui, "param_set", json!({"target": target, "values": {p.param: keys_json(p.param, &keys, Around::STAY)}, "label": label}));
    }
}
/// The step of a pass that is made once more with its end: taken back when nothing came after it.
fn take_back(s: &Session, serial: u64) {
    if serial != 0 && s.app.engine.doc.position().1 == serial {
        s.app.engine.doc.undo();
    }
}
fn label_of(param: &str, s: &Session, id: Id) -> String {
    let name = schemas::track_audio().def(param).map_or("", param_name);
    format!("{} · {name} · {}", tr("audio.write"), s.seq().map(|q| s.name(&strip_obj(q, id))).unwrap_or_default())
}
impl Session {
    /// A gesture that sets controls of a strip, its sends or its effects while it plays, in a writing mode: it is written as automation. False: it is not one.
    pub(crate) fn ride(&mut self, ui: &mut Ui, phase: EditPhase, label: &str, args: &Value) -> bool {
        // (controls say "at the playhead": a value that is animated gets its key there. Another time is an edit of that place)
        let here = args.get("at").is_none_or(|a| a == "playhead");
        if phase == EditPhase::Once || !here || !self.toggles.automation {
            return false;
        }
        let target = match (args["target"].as_str(), args["targets"].as_array().map(|v| v.as_slice())) {
            (Some(t), _) => t.to_string(),
            (_, Some([t])) => t.as_str().unwrap_or("").to_string(),
            _ => return false,
        };
        let Some(vals) = args["values"].as_object().filter(|v| !v.is_empty()) else { return false };
        let Some(strip) = self.strip_of(&target) else { return false };
        let mode = self.audio.mode(strip);
        if mode == Mode::Read {
            return false;
        }
        let key = format!("{target}|{}", vals.keys().cloned().collect::<Vec<_>>().join(","));
        if !self.f.playing && !self.audio.writer.riding(&key) {
            return false;
        }
        // one number, as it is now; everything else is set as before
        let mut v: Vec<(String, f32, f32)> = vec![];
        for (p, x) in vals {
            let x = match x {
                Value::Number(n) => n.as_f64().unwrap_or(0.0) as f32,
                Value::Bool(b) => *b as u8 as f32,
                _ => return false,
            };
            let Some((o, t, id)) = self.param_at(&format!("{target}.{p}")) else { return false };
            let Some(r) = self.table_ref(&o, t) else { return false };
            let Some(d) = r.schema.def(&id).filter(|d| d.ty.comps() == 1 && d.ty != ParamType::Str) else { return false };
            v.push((id.to_string(), x.clamp(d.min, d.max), r.set.float(r.schema, &id, r.t)))
        }
        let mut w = std::mem::take(&mut self.audio.writer);
        let w_ = &mut w;
        w_.ride(self, ui, &key, &target, mode, &v, phase, label);
        self.audio.writer = w;
        true
    }
    /// The strip that a thing of the mixer belongs to: tracks and buses themselves, their sends and their effects; 0 = the main output.
    pub(crate) fn strip_of(&self, target: &str) -> Option<Id> {
        let q = self.seq()?;
        if target == "master" {
            return Some(0);
        }
        let num = |p: &str| target.strip_prefix(p).and_then(|x| x.parse::<Id>().ok());
        if let Some(n) = num("send:") {
            return q.feeds().find(|f| f.1.sends.iter().any(|s| s.id == n)).map(|f| f.0);
        }
        if let Some(n) = num("fx:") {
            let on = |l: &[Effect]| l.iter().any(|e| e.id == n);
            return q.audio.iter().find(|t| on(&t.afx)).map(|t| t.id).or_else(|| q.buses.iter().find(|b| on(&b.afx)).map(|b| b.id)).or_else(|| on(&q.master_fx).then_some(0));
        }
        if target.starts_with("bus:") || target.starts_with("track:") {
            return q.audio.iter().map(|t| t.id).chain(q.buses.iter().map(|b| b.id)).find(|id| strip_addr(self, *id) == target);
        }
        None
    }
}
/// Once per frame: passes begin with playback (Write) and end with it.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let mut w = std::mem::take(&mut s.audio.writer);
    let playing = s.f.playing && s.toggles.automation;
    if playing && !w.playing {
        let ids: Vec<Id> = s.audio.modes.iter().filter(|(_, m)| **m == Mode::Write).map(|(i, _)| *i).collect();
        for id in ids {
            if !w.begin(s, ui, id, "volume") {
                continue;
            }
            let Some(p) = w.passes.get_mut(&id) else { continue };
            p.latched = true;
            if p.old.is_empty() {
                continue;
            }
            // the value of the start replaces the old curve from here on
            let (target, label) = (strip_addr(s, id), label_of(p.param, s, id));
            let keys = punch(&p.old, &p.samples, p.base, false);
            s.run(ui, "param_set", json!({"target": target, "values": {p.param: keys_json(p.param, &keys, Around::STAY)}, "label": label}));
            p.serial = s.app.engine.doc.position().1;
        }
    }
    if !playing && w.playing {
        let ids: Vec<Id> = w.passes.keys().copied().collect();
        let at = s.f.t.secs();
        // (the moves first: each is joined with the step that it made)
        w.end_rides(s, ui, at);
        for id in ids {
            w.commit(s, ui, id, at);
        }
    }
    w.playing = playing;
    s.audio.writer = w;
}
/// The curve after a pass: old keyframes outside of it, the samples thinned to what is audible, and a ramp back at its end.
pub fn punch(old: &[Keyframe], samples: &[(f64, f32)], base: f32, finish: bool) -> Vec<Keyframe> {
    let mut pass: Vec<(f64, f32)> = samples.to_vec();
    // looping or jumping back starts again: the latest pass wins
    if let Some(i) = (1..pass.len()).rev().find(|i| pass[*i].0 < pass[*i - 1].0) {
        pass.drain(..i);
    }
    let Some((a, _)) = pass.first().copied() else { return old.to_vec() };
    let (b, last) = pass[pass.len() - 1];
    let at = |x: f64| -> f32 {
        if old.is_empty() {
            return base;
        }
        let mut set = ParamSet::default();
        let _ = set.set_keys(schemas::track_audio(), "volume", old.to_vec());
        set.float(schemas::track_audio(), "volume", Time::from_secs(x))
    };
    let mut out: Vec<Keyframe> = old.iter().filter(|k| k.t.secs() < a - 1e-6 || (finish && k.t.secs() > b + RAMP)).copied().collect();
    let key = |t: f64, v: f32| Keyframe { interp: Interp::Linear, ..Keyframe::vec(Time::from_secs(t), [v, 0.0, 0.0, 0.0]) };
    if old.is_empty() && a > 0.0 && (pass[0].1 - base).abs() > 0.05 {
        out.push(key((a - 0.01).max(0.0), base));
    }
    out.extend(thin(&pass, 0.1).into_iter().map(|(t, v)| key(t, v)));
    if finish {
        let back = at(b + RAMP);
        if (back - last).abs() > 0.05 {
            out.push(key(b + RAMP, back));
        }
    }
    out.sort_by_key(|k| k.t);
    out
}
/// Points of a polyline that keep it within `tol` of all others (Douglas–Peucker).
pub fn thin(p: &[(f64, f32)], tol: f32) -> Vec<(f64, f32)> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let mut keep = vec![false; p.len()];
    keep[0] = true;
    keep[p.len() - 1] = true;
    let mut todo = vec![(0, p.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let (x0, x1) = (p[a], p[b]);
        let (mut worst, mut at) = (tol, None);
        for (i, q) in p.iter().enumerate().take(b).skip(a + 1) {
            let k = if x1.0 > x0.0 { (q.0 - x0.0) / (x1.0 - x0.0) } else { 0.0 };
            let d = (q.1 - (x0.1 + (x1.1 - x0.1) * k as f32)).abs();
            if d > worst {
                (worst, at) = (d, Some(i));
            }
        }
        if let Some(i) = at {
            keep[i] = true;
            todo.extend([(a, i), (i, b)]);
        }
    }
    p.iter().zip(keep).filter(|x| x.1).map(|x| *x.0).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passes_replace_what_they_cover() {
        let k = |t: f64, v: f32| Keyframe { interp: Interp::Linear, ..Keyframe::vec(Time::from_secs(t), [v, 0.0, 0.0, 0.0]) };
        let old = [k(0.0, 0.0), k(4.0, -8.0), k(10.0, -8.0)];
        let s: Vec<(f64, f32)> = (0..=40).map(|i| (3.0 + i as f64 * 0.05, -20.0)).collect();
        let n = punch(&old, &s, 0.0, true);
        let at = |t: f64| {
            let mut p = ParamSet::default();
            p.set_keys(schemas::track_audio(), "volume", n.clone()).unwrap();
            p.float(schemas::track_audio(), "volume", Time::from_secs(t))
        };
        assert!((at(4.0) + 20.0).abs() < 0.2);
        assert!((at(5.2) + 8.0).abs() < 0.2, "back on the old curve after the ramp: {}", at(5.2));
        assert!((at(0.0)).abs() < 1e-3);
        assert!(n.len() <= 6, "thinned: {}", n.len());
        // still going: nothing after the pass comes back yet
        assert!(punch(&old, &s, 0.0, false).last().unwrap().t.secs() <= 5.01);
        // without keyframes before: the old value stays in front of the pass
        let n = punch(&[], &[(2.0, -6.0), (3.0, -6.0)], 1.0, true);
        assert_eq!((n[0].v[0], n.last().unwrap().v[0]), (1.0, 1.0));
        assert_eq!(thin(&[(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (3.0, 0.0)], 0.01).len(), 3);
    }
}
