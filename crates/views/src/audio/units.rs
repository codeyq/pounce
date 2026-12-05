//! Windows of plug-ins (Audio Units, VST3): what somebody turns in one is a gesture of this window (one undo step, automation where it is written), what the project says is
//! told to it, and what the plug-in remembers beside its parameters is kept when it closes.
use super::*;
use pn_audio::au::control::{self, Said, Say};
use pn_base::Id;
use pn_ui::prelude::*;
use serde_json::json;
use std::collections::HashMap;
use std::time::Instant;

pub const STRINGS: &[Entry] = &[
    ("units.settings", "Plug-in settings", "插件设置"),
    ("units.gone", "{name}: the plug-in ended, and its window with it", "{name}:插件已退出,窗口随之关闭"),
    ("units.choose", "Select a plug-in of another maker (Audio Unit or VST3)", "请选择一个其他厂商的插件（音频单元或 VST3）"),
];
/// Seconds after which a value that came without a gesture is one.
const ALONE: f32 = 0.5;
#[derive(Default)]
pub struct State {
    /// The knob that is turned: effect, parameter, has it a value yet, by itself since when (no gesture was told), its last value.
    held: Option<Held>,
    /// Windows that are open, and the values that they have been told.
    open: HashMap<Id, Vec<(u32, f32)>>,
    /// This window is woken when one of them says something.
    awake: bool,
    /// What tests say windows have said.
    pub inject: Vec<Said>,
    /// What windows were told in the last pass: effect, parameter, value.
    pub told: Vec<(Id, u32, f32)>,
}
struct Held {
    effect: Id,
    param: u32,
    begun: bool,
    alone: Option<Instant>,
    v: f32,
}
/// The parameter of the project that a parameter of the plug-in is, and the value that it has there.
fn place(kind: &str, p: u32, v: f32) -> Option<(String, &'static ParamDef, f32)> {
    let id = format!("p{p}");
    let d = pn_model::plugins::find(kind)?.def(&id)?;
    let k = pn_audio::au::known(kind)?;
    let x = k.params.iter().find(|x| x.id == p)?;
    let base = if x.choices.len() > 1 && !x.toggle { x.min } else { 0.0 };
    Some((id, d, v - base))
}
fn value(d: &ParamDef, v: f32) -> serde_json::Value {
    match d.ty {
        ParamType::Bool => json!(v > 0.5),
        ParamType::Choice => d.choices.get(v.round().max(0.0) as usize).map_or(json!(v.round()), |c| json!(c)),
        _ => json!(v),
    }
}
/// Values of an effect as its plug-in has them, at the playhead.
fn values(s: &Session, effect: Id) -> Vec<(u32, f32)> {
    let Some(e) = s.seq().and_then(|q| crate::objects::find_fx(q, effect)) else { return vec![] };
    let (Some(t), Some(k)) = (pn_model::plugins::find(&e.kind), pn_audio::au::known(&e.kind)) else { return vec![] };
    k.params
        .iter()
        .filter(|p| p.writable)
        .filter_map(|p| {
            let base = if p.choices.len() > 1 && !p.toggle { p.min } else { 0.0 };
            let i = t.find(&format!("p{}", p.id))?;
            Some((p.id, e.params.f(t, i, s.f.t) + base))
        })
        .collect()
}
fn set(s: &mut Session, ui: &mut Ui, phase: EditPhase, h: (Id, u32, f32)) {
    let (effect, param, v) = h;
    let Some(kind) = s.seq().and_then(|q| crate::objects::find_fx(q, effect)).map(|e| e.kind.clone()) else { return };
    let Some((id, d, v)) = place(&kind, param, v) else { return };
    let label = format!("{} · {}", crate::objects::schema_name(pn_model::plugins::find(&kind).unwrap_or(schemas::track_audio())), d.en);
    s.set(ui, phase, &label, "param_set", json!({"target": format!("fx:{effect}"), "values": {&id: value(d, v)}, "at": "playhead"}));
}
fn finish(s: &mut Session, ui: &mut Ui, st: &mut State) {
    if let Some(h) = st.held.take().filter(|h| h.begun) {
        set(s, ui, EditPhase::End, (h.effect, h.param, h.v));
    }
}
/// Once per pass.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let mut st = std::mem::take(&mut s.audio.units);
    if !std::mem::replace(&mut st.awake, true) {
        let waker = ui.waker();
        control::wake_with(move || waker.wake());
    }
    let mut all = std::mem::take(&mut st.inject);
    all.extend(control::take());
    for Said { effect, kind, say } in all {
        match say {
            Say::Shown(true) => {
                st.open.insert(effect, values(s, effect));
            }
            // (the command that asked for it says so)
            Say::Shown(false) => {}
            Say::Begin(p) => {
                finish(s, ui, &mut st);
                st.held = Some(Held { effect, param: p, begun: false, alone: None, v: 0.0 });
            }
            Say::Value(p, v) => {
                let mine = st.held.as_ref().is_some_and(|h| (h.effect, h.param) == (effect, p));
                if !mine {
                    finish(s, ui, &mut st);
                    st.held = Some(Held { effect, param: p, begun: false, alone: Some(Instant::now()), v });
                }
                if let Some(h) = &mut st.held {
                    let phase = if std::mem::replace(&mut h.begun, true) { EditPhase::Change } else { EditPhase::Begin };
                    h.v = v;
                    h.alone = h.alone.map(|_| Instant::now());
                    set(s, ui, phase, (effect, p, v));
                }
                // it knows that itself
                if let Some(x) = st.open.get_mut(&effect).and_then(|l| l.iter_mut().find(|x| x.0 == p)) {
                    x.1 = v
                }
            }
            Say::End(p) => {
                if st.held.as_ref().is_some_and(|h| (h.effect, h.param) == (effect, p)) {
                    finish(s, ui, &mut st);
                }
            }
            Say::Closed(state) => {
                finish(s, ui, &mut st);
                st.open.remove(&effect);
                if let Some(b) = state.filter(|_| s.seq().is_some_and(|q| crate::objects::find_fx(q, effect).is_some())) {
                    let label = tr("units.settings").text;
                    s.run(ui, "audio_units", json!({"op": "keep", "fx": format!("fx:{effect}"), "state": pn_base::base64_encode(&b), "label": label}));
                }
            }
            Say::Gone => {
                finish(s, ui, &mut st);
                // one that went with its effect says nothing
                if st.open.remove(&effect).is_some() && s.seq().is_some_and(|q| crate::objects::find_fx(q, effect).is_some_and(|e| e.enabled)) {
                    let name = pn_audio::au::known(&kind).map(|k| k.component.name.clone()).unwrap_or(kind);
                    s.toast(ui, Toast::new(ToastKind::Error, trf("units.gone", &[("name", &name)])));
                }
            }
        }
    }
    if let Some(h) = &st.held
        && let Some(t) = h.alone
    {
        let left = ALONE - t.elapsed().as_secs_f32();
        if left <= 0.0 { finish(s, ui, &mut st) } else { ui.repaint_after(left + 0.01) }
    }
    // what is another value now (undo, another control, automation at the playhead)
    let held = st.held.as_ref().map(|h| (h.effect, h.param));
    st.told.clear();
    for (effect, told) in &mut st.open {
        let now = values(s, *effect);
        for (p, v) in now.iter().filter(|(p, v)| held != Some((*effect, *p)) && told.iter().any(|t| t.0 == *p && t.1 != *v)) {
            st.told.push((*effect, *p, *v));
            let _ = control::set(*effect, *p, *v);
        }
        if held.is_none_or(|h| h.0 != *effect) {
            *told = now
        }
    }
    s.audio.units = st;
}
/// The plug-in of another maker that is selected.
pub fn chosen(s: &Session) -> Option<Id> {
    let q = s.seq()?;
    let of = |o: &Obj| match o {
        Obj::Fx(_, f) => crate::objects::find_fx(q, *f).filter(|e| pn_model::plugins::hosted(&e.kind)).map(|e| e.id),
        _ => None,
    };
    s.subjects().iter().find_map(of)
}
/// `audio.unitWindow`
pub fn toggle(s: &mut Session, ui: &mut Ui) {
    let Some(f) = chosen(s) else { return };
    let label = ui.cmds.label("audio.unitWindow");
    let args = json!({"op": "window", "fx": format!("fx:{f}"), "show": !control::shown(f)});
    crate::verbs::media::background(s, ui, &label, "plugin", "audio_units", args);
}
