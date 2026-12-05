//! What a photo has beside its grade, by one number each: haze taken out, clarity, texture, sharpening, fringes, a vignette, grain, black and white. Each is an effect
//! as film has it, of the group where photos are developed together; at 0 it is gone.
use super::*;

/// Value of `photo op=edit`, the effect, and the parameter of it.
pub const ALL: [(&str, &str, &str); 13] = [
    ("dehaze", "dehaze", "amount"),
    ("clarity", "clarity", "clarity"),
    ("texture", "clarity", "texture"),
    ("vignette", "vignette", "amount"),
    ("grain", "film_grain", "amount"),
    ("black_and_white", "monochrome", "amount"),
    ("sharpening", "unsharp_mask", "amount"),
    ("sharpening_radius", "unsharp_mask", "radius"),
    ("sharpening_masking", "unsharp_mask", "edges"),
    ("purple_fringe", "chromatic_correction", "purple"),
    ("green_fringe", "chromatic_correction", "green"),
    ("aberration_red", "chromatic_correction", "red"),
    ("aberration_blue", "chromatic_correction", "blue"),
];
/// Those that are nothing without another: an effect is there as long as one of the others is.
const HOW: [&str; 2] = ["sharpening_radius", "sharpening_masking"];
/// Values that are another number in the effect: what one is of it. A radius of 1 is a pixel of a file of 24 megapixels; colour edges lie
/// within a thousandth of the picture; a mask of the whole contrast of an effect would leave no edge of a photo (measured on one of ISO 4000: at 15 % the grain of a wall
/// is as without sharpening, at 4 % so is most of it, and a face is sharp).
const SCALE: [(&str, f32); 4] = [("sharpening_radius", 0.27), ("sharpening_masking", 0.15), ("aberration_red", 0.04), ("aberration_blue", 0.04)];
/// Sharpening begins with the edges of one pixel, and leaves what is smooth half alone.
const FIRST: [(&str, f32); 2] = [("sharpening_radius", 1.0), ("sharpening_masking", 20.0)];
fn scale(k: &str) -> f32 {
    SCALE.iter().find(|s| s.0 == k).map_or(1.0, |s| s.1)
}
pub(super) fn is(k: &str) -> bool {
    ALL.iter().any(|e| e.0 == k)
}
/// The value `aberration_red` (`aberration_blue`) that takes back a channel which lies so many pixels too far out at the corner of a picture of so many lines.
/// (The effect counts in pixels of a frame of 1080 lines.)
pub fn aberration(pixels: f64, lines: f64) -> f32 {
    (pixels * 1080.0 / lines / scale("aberration_red") as f64).round().clamp(-100.0, 100.0) as f32 + 0.0
}
fn schema(kind: &str) -> Result<&'static pn_model::ParamSchema> {
    schemas::video_fx(kind).with_context(|| format!("there is no effect '{kind}'"))
}
/// How much of one there is.
pub fn value(fx: &[Effect], k: &str) -> f32 {
    let Some((_, kind, param)) = ALL.iter().find(|e| e.0 == k) else { return 0.0 };
    let Some(e) = fx.iter().find(|e| e.kind == *kind && e.enabled) else { return 0.0 };
    schema(kind).ok().and_then(|s| s.find(param).map(|i| e.params.f(s, i, Time::ZERO))).unwrap_or(0.0) / scale(k)
}
/// `ids`: numbers for those that are made.
pub(super) fn set(fx: &mut Vec<Effect>, ids: &[Id], values: &[(&String, &Value)]) -> Result<()> {
    let mut free = ids.iter();
    // what an effect is made by comes before how it is
    let mut values = values.to_vec();
    values.sort_by_key(|v| HOW.contains(&v.0.as_str()));
    for (k, x) in values {
        let (_, kind, param) = ALL.iter().find(|e| e.0 == k.as_str()).context("no such effect")?;
        let s = schema(kind)?;
        let own = || ALL.iter().filter(move |e| e.1 == *kind && !HOW.contains(&e.0)).map(|e| e.2);
        if !fx.iter().any(|e| e.kind == *kind) {
            ensure!(!HOW.contains(&k.as_str()), "{k}: there is nothing that it is of; {} comes first", k.split('_').next().unwrap_or(""));
            let mut e = Effect::new(*free.next().context("no number is free")?, kind);
            schemas::begin(kind, &mut e.params);
            // (an effect of film begins with something: of a photo there is what was set)
            own().try_for_each(|o| e.params.set_f(s, o, 0.0))?;
            // (a fringe is a few pixels of the file wide, not of a frame of film)
            if *kind == "chromatic_correction" {
                e.params.set_f(s, "radius", 1.0)?
            }
            for (f, v) in FIRST {
                if let Some(x) = ALL.iter().find(|x| x.0 == f && x.1 == *kind) {
                    e.params.set_f(s, x.2, v * scale(f))?
                }
            }
            fx.push(e)
        }
        let e = fx.iter_mut().find(|e| e.kind == *kind).context("effect")?;
        e.enabled = true;
        match (scale(k), x.as_f64()) {
            (m, Some(v)) if m != 1.0 => e.params.set_json(s, param, &json!(v as f32 * m), None)?,
            _ => e.params.set_json(s, param, x, None)?,
        }
        let none = own().all(|o| s.find(o).is_some_and(|i| e.params.f(s, i, Time::ZERO) == 0.0));
        if none {
            fx.retain(|e| e.kind != *kind)
        }
    }
    Ok(())
}
