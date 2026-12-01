//! Attributes of clips by name: what is pasted or removed.
use super::*;
use pn_model::edit::{Attributes, KeyGroups, PasteAttrs};

/// `video`: all settings of the picture (transform, crop, composite, lens, stabilization); `audio`: all of the sound (volume, pitch and the curves of
/// its fades); `effects`: fx and afx.
pub(super) const NAMES: &[&str] = &[
    "video", "audio", "speed", "effects", "grade", "pipeline", "title_style", "fades", "transform", "crop", "composite", "lens", "stabilization", "volume", "pitch", "fx", "afx", "input",
];
/// What a paste without `what` takes: all but speed, fades and how a recording is read (`input`).
const USUAL: &[&str] = &["video", "audio", "effects", "grade", "pipeline", "title_style"];
/// The kinds that are pasted, by their names.
pub(super) fn named(a: &Args) -> Vec<&'static str> {
    let w = a.strings("what");
    if w.is_empty() { USUAL.to_vec() } else { NAMES.iter().copied().filter(|n| w.iter().any(|x| x == n)).collect() }
}
/// What a copied clip has beside what can be pasted, or was: fades, transitions, versions.
pub(super) fn beside(c: &Clip, what: &Attributes) {
    let fades: Vec<String> = [("in", c.fade_in), ("out", c.fade_out)].into_iter().filter(|f| f.1.0 > 0).map(|f| format!("{:.2} s {}", f.1.secs(), f.0)).collect();
    if !fades.is_empty() && !what.fades {
        crate::value::warn(format!("clip:{} has fades ({}), which were not pasted: what=[\"fades\"] pastes them", c.id, fades.join(", ")))
    }
    if c.input.is_own() && !what.input {
        crate::value::warn(format!("clip:{} is read in its own way ({}), which was not pasted: what=[\"input\"] pastes it", c.id, crate::words::reading(&c.input)))
    }
    let cuts: Vec<String> = [("head", &c.head), ("tail", &c.tail)].into_iter().filter_map(|(e, t)| Some(format!("{} at its {e}", t.as_ref()?.kind))).collect();
    if !cuts.is_empty() {
        crate::value::warn(format!("clip:{} has transitions ({}), which belong to its cuts and were not pasted: transition(op=set) on the other clips", c.id, cuts.join(", ")))
    }
    // (the place of the one in use is among them)
    let n = c.versions.len().saturating_sub(1);
    if n > 0 && what.attrs.grade {
        crate::value::warn(format!("clip:{} has {n} other version{} of its grade, which {} not pasted: the grade that is shown was", c.id, if n == 1 { "" } else { "s" }, if n == 1 { "was" } else { "were" }))
    }
}
/// Clips that a paste could not change: none of the attributes is for their half (pictures, sound), or what was copied is all of the other.
/// `copied`: whether there were pictures, and sound, on the clipboard.
pub(super) fn reached_nothing(p: &Project, was: &Sequence, clips: &[Id], put: &[&str], copied: (bool, bool)) {
    const SOUND: &[&str] = &["audio", "afx", "volume", "pitch", "effects", "speed", "fades"];
    const PICTURE: &[&str] = &["video", "fx", "grade", "pipeline", "title_style", "transform", "crop", "composite", "lens", "stabilization", "effects", "speed", "fades", "input"];
    let same = |id: &Id| was.clip(*id).zip(p.seq(was.id).and_then(|s| s.clip(*id))).is_some_and(|(a, b)| a == b);
    for (kind, own, there, is, are, other) in [(TrackKind::Audio, SOUND, copied.1, "is sound", "are sound", "pictures"), (TrackKind::Video, PICTURE, copied.0, "is a picture", "are pictures", "sound")] {
        let left: Vec<Id> = clips.iter().copied().filter(|i| was.find(*i).is_some_and(|f| f.0.kind == kind) && same(i)).collect();
        let meant: Vec<&str> = put.iter().copied().filter(|n| own.contains(n)).collect();
        let Some(first) = left.first().filter(|_| meant.is_empty() || !there) else { continue };
        let who = if left.len() > 1 { format!("{} and {} more {are}", cid(*first), left.len() - 1) } else { format!("{} {is}", cid(*first)) };
        let why = if meant.is_empty() { format!("{} {} of {other}", put.join(", "), if put.len() == 1 { "is" } else { "are" }) } else { format!("what was copied is {other}") };
        crate::value::warn(format!("{who}, and {why}: nothing was pasted there"))
    }
}
pub(super) fn chosen(a: &Args) -> Result<Attributes> {
    let keys = match a.str("keyframes") {
        Some("only") => KeyGroups::Only,
        Some("without") => KeyGroups::Without,
        _ => KeyGroups::With,
    };
    let w = a.strings("what");
    if w.is_empty() {
        ensure!(a.op() != "remove_attributes", "remove_attributes needs what: {}", NAMES.join(", "));
        let attrs = PasteAttrs { grade: true, transform: true, fx: true, audio: true, afx: true, speed: false, pipeline: true, title_style: true };
        return Ok(Attributes { attrs, keys, ..Default::default() });
    }
    for x in &w {
        ensure!(NAMES.contains(&x.as_str()), "'{x}' is no attribute: {}", NAMES.join(", "))
    }
    let has = |k: &str| w.iter().any(|x| x == k);
    let attrs = PasteAttrs {
        grade: has("grade"),
        transform: has("video"),
        fx: has("fx") || has("effects"),
        audio: has("audio"),
        afx: has("afx") || has("effects"),
        speed: has("speed"),
        pipeline: has("pipeline"),
        title_style: has("title_style"),
    };
    let groups = ["transform", "crop", "composite", "lens", "stabilization", "volume", "pitch"].into_iter().filter(|g| has(g)).map(String::from).collect();
    Ok(Attributes { attrs, groups, fades: has("fades"), input: has("input"), keys })
}
