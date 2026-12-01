//! The inspector settings DaVinci Resolve writes into OTIO (`metadata.Resolve_OTIO` of "Resolve Effect" entries): transform, crop, opacity, faders,
//! volume, pan. Read only: these blocks are an application's private data, and their reader refuses a whole timeline over a detail.
use crate::build::Import;
use pn_base::*;
use pn_model::*;
use serde_json::Value;

struct Param<'a> {
    id: &'a str,
    value: &'a Value,
    keys: Vec<(i64, &'a Value)>,
    max: f64,
}
pub(super) fn apply(clip: &Value, c: &mut Clip, media: Option<(u32, u32)>, imp: &mut Import) {
    let rate = imp.rate;
    let (sw, sh) = (imp.size.0 as f64, imp.size.1 as f64);
    // pan, tilt and crop are fractions of the picture as fitted into the frame
    let (pw, ph) = match media {
        Some((w, h)) if w > 0 && h > 0 => {
            let k = (sw / w as f64).min(sh / h as f64);
            (w as f64 * k, h as f64 * k)
        }
        _ => (sw, sh),
    };
    for e in clip.get("effects").and_then(Value::as_array).into_iter().flatten() {
        let Some(m) = e.get("metadata").and_then(|m| m.get("Resolve_OTIO")).filter(|m| m.get("Parameters").is_some()) else { continue };
        let effect = m.get("Effect Name").and_then(Value::as_str).unwrap_or("");
        let params = params(m);
        if params.is_empty() {
            continue;
        }
        if m.get("Enabled").and_then(Value::as_bool) == Some(false) {
            imp.notes.dropped(&format!("disabled Resolve effect '{effect}'"), &c.name);
            continue;
        }
        for p in &params {
            let frames = |v: &Value| rate.from_frame(v.as_f64().unwrap_or(0.0).round().clamp(0.0, 1e7) as i64);
            let done = match p.id {
                "transformationZoomX" => set(c, "zoom", 0, 1.0, 0.0, p, rate),
                "transformationZoomY" => set(c, "zoom", 1, 1.0, 0.0, p, rate),
                "transformationPan" => set(c, "position", 0, pw, 0.0, p, rate),
                "transformationTilt" => set(c, "position", 1, -ph, 0.0, p, rate),
                "transformationRotationAngle" => set(c, "rotation", 0, -1.0, 0.0, p, rate),
                "transformationPitch" => set(c, "pitch", 0, 1.0, 0.0, p, rate),
                "transformationYaw" => set(c, "yaw", 0, 1.0, 0.0, p, rate),
                "transformationFlipX" => set(c, "flip_h", 0, 1.0, 0.0, p, rate),
                "transformationFlipY" => set(c, "flip_v", 0, 1.0, 0.0, p, rate),
                "transformationZoomLink" | "transformationAnchorPoint" if p.keys.is_empty() && neutral(p.value) => true,
                "cropLeft" => set(c, "crop", 0, pw, 0.0, p, rate),
                "cropRight" => set(c, "crop", 1, pw, 0.0, p, rate),
                "cropTop" => set(c, "crop", 2, ph, 0.0, p, rate),
                "cropBottom" => set(c, "crop", 3, ph, 0.0, p, rate),
                "opacity" => set(c, "opacity", 0, 1.0, 0.0, p, rate),
                "videoFaderIn" | "faderIn" => {
                    c.fade_in = frames(p.value);
                    true
                }
                "videoFaderOut" | "faderOut" => {
                    c.fade_out = frames(p.value);
                    true
                }
                "volume" => set_audio(c, "volume", 1.0, p, rate),
                "pan" => set_audio(c, "pan", if p.max > 0.0 && p.max <= 1.0 { 100.0 } else { 1.0 }, p, rate),
                _ => p.keys.is_empty() && neutral(p.value),
            };
            if !done {
                imp.notes.dropped(&format!("Resolve {effect} setting '{}'", p.id), &c.name);
            }
        }
    }
}
fn params(m: &Value) -> Vec<Param<'_>> {
    let list = m.get("Parameters").and_then(Value::as_array).into_iter().flatten();
    list.filter_map(|p| {
        let id = p.get("Parameter ID")?.as_str()?;
        let mut keys: Vec<(i64, &Value)> = p
            .get("Key Frames")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.trim().parse().ok()?, v)))
            .collect();
        keys.sort_by_key(|k| k.0);
        Some(Param {
            id,
            value: p.get("Parameter Value").unwrap_or(&Value::Null),
            keys,
            max: p.get("maxValue").and_then(Value::as_f64).unwrap_or(0.0),
        })
    })
    .collect()
}
fn neutral(v: &Value) -> bool {
    matches!(v, Value::Null | Value::Bool(_))
        || v.as_f64() == Some(0.0)
        || v.as_array().is_some_and(|a| a.iter().all(|x| x.as_f64() == Some(0.0)))
}
fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_bool().map(|b| b as u8 as f64))
}

fn set(c: &mut Clip, id: &str, comp: usize, scale: f64, add: f64, p: &Param, rate: FrameRate) -> bool {
    store(&mut c.video, schemas::clip_video(), id, comp, scale, add, p, rate, c.key_origin)
}
fn set_audio(c: &mut Clip, id: &str, scale: f64, p: &Param, rate: FrameRate) -> bool {
    store(&mut c.audio, schemas::clip_audio(), id, 0, scale, 0.0, p, rate, c.key_origin)
}
/// One component of a parameter, static or animated; the other components keep what they have.
fn store(
    set: &mut ParamSet,
    s: &'static ParamSchema,
    id: &str,
    comp: usize,
    scale: f64,
    add: f64,
    p: &Param,
    rate: FrameRate,
    origin: Time,
) -> bool {
    let Some(def) = s.def(id) else { return false };
    let conv = |v: f64| (v * scale + add) as f32;
    if p.keys.is_empty() {
        let Some(v) = number(p.value) else { return false };
        let mut x = set.value(s, id, origin);
        x[comp] = conv(v);
        return set.set(s, id, x, None).is_ok();
    }
    let mut keys: Vec<Keyframe> = set.keys(id).map(|k| k.to_vec()).unwrap_or_default();
    let base = keys.clone();
    let mut mine = vec![];
    for (i, (frame, k)) in p.keys.iter().enumerate() {
        let Some(v) = k.get("Value").and_then(number) else { return false };
        if frame.abs() > 100_000_000 {
            return false;
        }
        let t = origin + rate.from_frame(*frame);
        let mut x = if base.is_empty() { set.find(id).map_or(def.def, |p| p.v) } else { eval_keys(&base, t, false) };
        x[comp] = conv(v);
        let mut key = Keyframe::vec(t, x);
        if let Some((next, n)) = p.keys.get(i + 1) {
            if let Some(ease) = ease(*frame, k, *next, n) {
                (key.interp, key.ease) = (Interp::Bezier, ease);
            }
        }
        mine.push(key);
    }
    // the two axes are keyed at the same times in practice; other times are sampled
    for k in &mut keys {
        k.v[comp] = eval_keys(&mine, k.t, false)[comp];
    }
    keys.retain(|k| mine.iter().all(|m| m.t != k.t));
    keys.extend(mine);
    set.set_keys(s, id, keys).is_ok()
}
/// Bezier handles are offsets [frames, value] from their keys.
fn ease(f0: i64, a: &Value, f1: i64, b: &Value) -> Option<[f32; 4]> {
    let handle = |k: &Value, name: &str| -> Option<(f64, f64)> {
        let h = k.get(name)?;
        let h = h.get(name).unwrap_or(h).as_array()?;
        Some((h.first()?.as_f64()?, h.get(1)?.as_f64()?))
    };
    let (out, inn) = (handle(a, "OutBez"), handle(b, "InBez"));
    if out.is_none() && inn.is_none() {
        return None;
    }
    let (dt, dv) = ((f1 - f0) as f64, b.get("Value").and_then(number)? - a.get("Value").and_then(number)?);
    if dt <= 0.0 || dv == 0.0 {
        return None;
    }
    let (o, i) = (out.unwrap_or((dt / 3.0, dv / 3.0)), inn.unwrap_or((-dt / 3.0, -dv / 3.0)));
    let e = [o.0 / dt, o.1 / dv, 1.0 + i.0 / dt, 1.0 + i.1 / dv];
    e.iter().all(|x| x.is_finite() && x.abs() < 100.0).then(|| e.map(|x| x as f32))
}
