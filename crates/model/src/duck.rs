//! What a track ducks under, and what its gate and its compressor listen to: the track itself, by its id, wherever it lies (`duck_source`,
//! `gate_key`, `comp_key` of its sound: "track:12"; "" = nothing for ducking, its own sound for the others).
use crate::model::*;
use crate::params::ParamSet;
use pn_base::*;
use std::collections::HashMap;
use std::sync::Arc;

pub const SOURCE: &str = "duck_source";
pub const GATE_KEY: &str = "gate_key";
pub const COMP_KEY: &str = "comp_key";
/// Every parameter that names a track of sound, and the switch without which it means nothing.
pub const LISTENS: [(&str, &str); 3] = [(SOURCE, "duck_on"), (GATE_KEY, "gate_on"), (COMP_KEY, "comp_on")];
/// What the second input of a hosted plug-in hears ("track:12"; "" = nothing but the sound itself), on tracks and buses.
pub const FX_KEY: &str = "sidechain";
/// The track that an effect listens to.
pub fn fx_key(e: &Effect) -> Option<Id> {
    if crate::plugins::hosted(&e.kind) { named(&e.params, FX_KEY) } else { None }
}
/// Places of the tracks that effects listen to, `own` left out.
pub fn heard_by_fx(s: &Sequence, own: Id, fx: &[Effect]) -> Vec<usize> {
    fx.iter().filter(|e| e.enabled).filter_map(|e| fx_key(e).filter(|of| *of != own)).filter_map(|of| s.audio.iter().position(|x| x.id == of)).collect()
}
/// An effect of these listens to that track.
pub fn fx_hears(fx: &[Effect], track: Id) -> bool {
    fx.iter().any(|e| fx_key(e) == Some(track))
}
/// Effects listen to what those tracks are now.
pub fn fx_follow(fx: &mut [Effect], now: &HashMap<Id, Id>) {
    for e in fx {
        if let Some(n) = fx_key(e).and_then(|of| now.get(&of)) {
            set_named(&mut e.params, FX_KEY, Some(*n))
        }
    }
}
/// Would the track `own` hear itself, over the effects of others, when one of its effects listened to `to`? (What an effect hears is what comes out of the
/// effects of the other track, which would have to be there before it.)
pub fn in_a_circle(s: &Sequence, own: Id, to: Id) -> bool {
    let (mut seen, mut next) = (vec![to], vec![to]);
    while let Some(at) = next.pop() {
        if at == own {
            return true;
        }
        let Some(t) = s.audio.iter().find(|t| t.id == at) else { continue };
        for of in t.afx.iter().filter_map(fx_key).filter(|of| *of != at) {
            if !seen.contains(&of) {
                seen.push(of);
                next.push(of);
            }
        }
    }
    false
}
/// The track that is named, whether it is there or not.
pub fn source(p: &ParamSet) -> Option<Id> {
    id(p.text(SOURCE))
}
/// "track:12".
pub fn id(text: &str) -> Option<Id> {
    text.strip_prefix("track:").and_then(|n| n.parse().ok()).filter(|n| *n != 0)
}
pub fn set_source(p: &mut ParamSet, track: Option<Id>) {
    set_named(p, SOURCE, track)
}
/// The track that one of `LISTENS` names.
pub fn named(p: &ParamSet, which: &str) -> Option<Id> {
    id(p.text(which))
}
pub fn set_named(p: &mut ParamSet, which: &str, track: Option<Id>) {
    p.set_text(which, &track.map_or(String::new(), |t| format!("track:{t}")))
}
/// What a gate or compressor listens to.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Ear {
    Own,
    /// The place of an audio track of the timeline.
    Track(usize),
    /// A track that is not there: silence.
    Gone(Id),
}
/// `own`: the track or bus with these parameters.
pub fn ear(s: &Sequence, own: Id, p: &ParamSet, which: &str) -> Ear {
    match named(p, which).filter(|of| *of != own) {
        None => Ear::Own,
        Some(of) => s.audio.iter().position(|x| x.id == of).map_or(Ear::Gone(of), Ear::Track),
    }
}
/// What a strip listens to that is on: (which of `LISTENS`, the track), itself left out.
pub fn ears(own: Id, p: &ParamSet) -> Vec<(&'static str, Id)> {
    LISTENS.iter().filter(|(_, on)| switch(p, on)).filter_map(|(k, _)| Some((*k, named(p, k).filter(|of| *of != own)?))).collect()
}
/// Places of the tracks that it listens to, whatever for.
pub fn heard_by(s: &Sequence, own: Id, p: &ParamSet) -> Vec<usize> {
    ears(own, p).into_iter().filter_map(|(_, of)| s.audio.iter().position(|x| x.id == of)).collect()
}
/// What is wrong with the keys of a gate or compressor that is on.
pub fn key_faults(s: &Sequence, own: Id, p: &ParamSet) -> Vec<(&'static str, Why)> {
    let why = |of: Id| match s.audio.iter().find(|x| x.id == of) {
        None => Some(Why::Gone(of)),
        Some(x) => x.muted.then_some(Why::Muted(of)),
    };
    ears(own, p).into_iter().filter(|(k, _)| *k != SOURCE).filter_map(|(k, of)| Some((k, why(of)?))).collect()
}
/// The track that a track listens to, by its place: there, and not itself.
pub fn place(s: &Sequence, t: &Track) -> Option<usize> {
    let of = source(&t.audio).filter(|of| *of != t.id)?;
    s.audio.iter().position(|x| x.id == of)
}
/// The same of a bus.
pub fn place_of_bus(s: &Sequence, b: &crate::mixing::Bus) -> Option<usize> {
    let of = source(&b.audio)?;
    s.audio.iter().position(|x| x.id == of)
}
/// It can duck: the switch is on at some time.
pub fn on(t: &Track) -> bool {
    switched(&t.audio)
}
pub fn switched(p: &ParamSet) -> bool {
    switch(p, "duck_on")
}
/// On at some time.
pub fn switch(p: &ParamSet, on: &str) -> bool {
    p.keys(on).is_some_and(|k| k.iter().any(|k| !k.off && k.v[0] > 0.5)) || p.float(crate::schemas::track_audio(), on, Time::ZERO) > 0.5
}
/// Why a track that ducks ducks nothing.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// No source was chosen.
    None,
    /// The source is gone, or is no audio track of this timeline.
    Gone(Id),
    /// It is its own source.
    Itself,
    /// The source is muted.
    Muted(Id),
}
pub fn fault(s: &Sequence, t: &Track) -> Option<Why> {
    if t.kind == TrackKind::Audio { fault_of(s, t.id, &t.audio) } else { None }
}
/// The same of any strip (a bus).
pub fn fault_of(s: &Sequence, own: Id, p: &ParamSet) -> Option<Why> {
    if !switched(p) {
        return None;
    }
    match source(p) {
        None => Some(Why::None),
        Some(of) if of == own => Some(Why::Itself),
        Some(of) => match s.audio.iter().find(|x| x.id == of) {
            None => Some(Why::Gone(of)),
            Some(x) => x.muted.then_some(Why::Muted(of)),
        },
    }
}
/// Tracks of a copied timeline have other ids: what they listened to is the copy of it.
pub fn follow(s: &mut Sequence, now: &HashMap<Id, Id>) {
    crate::linked::follow(s, now);
    let to = |p: &ParamSet| -> Vec<(&'static str, Id)> { LISTENS.iter().filter_map(|(k, _)| Some((*k, *now.get(&named(p, k)?)?))).collect() };
    for t in &mut s.audio {
        for (k, n) in to(&t.audio) {
            set_named(&mut Arc::make_mut(t).audio, k, Some(n))
        }
        if t.afx.iter().any(|e| fx_key(e).is_some_and(|of| now.contains_key(&of))) {
            fx_follow(&mut Arc::make_mut(t).afx, now)
        }
    }
    for b in &mut s.buses {
        for (k, n) in to(&b.audio) {
            set_named(&mut Arc::make_mut(b).audio, k, Some(n))
        }
        if b.afx.iter().any(|e| fx_key(e).is_some_and(|of| now.contains_key(&of))) {
            fx_follow(&mut Arc::make_mut(b).afx, now)
        }
    }
}
