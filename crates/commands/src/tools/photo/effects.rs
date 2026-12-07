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
/// Values that are another number in the effect: what one is of it. A radius of 1 is a pixel of a file of 24 megapixels (the standard
/// deviation of the blur that is taken away: the effect has half of its number); colour edges lie
/// within a thousandth of the picture; a mask of the whole contrast of an effect would leave no edge of a photo (measured on one of ISO 4000: at 15 % the grain of a wall
/// is as without sharpening, at 4 % so is most of it, and a face is sharp).
const SCALE: [(&str, f32); 4] = [("sharpening_radius", 0.54), ("sharpening_masking", 0.15), ("aberration_red", 0.04), ("aberration_blue", 0.04)];
/// Sharpening begins with the edges of one pixel, and leaves what is smooth half alone.
const FIRST: [(&str, f32); 2] = [("sharpening_radius", 1.0), ("sharpening_masking", 20.0)];
fn scale(k: &str) -> f32 {
    SCALE.iter().find(|s| s.0 == k).map_or(1.0, |s| s.1)
}
/// What a value is that nobody set: 0, but for how an effect works.
pub fn usual(k: &str) -> f32 {
    FIRST.iter().find(|f| f.0 == k).map_or(0.0, |f| f.1)
}
/// From where to where a value goes, for a person and by command.
pub fn range(k: &str) -> (f32, f32) {
    match k {
        "dehaze" | "clarity" | "texture" | "vignette" | "aberration_red" | "aberration_blue" => (-100.0, 100.0),
        "sharpening_radius" => (0.5, 10.0),
        _ => (0.0, 100.0),
    }
}
pub(super) fn is(k: &str) -> bool {
    ALL.iter().any(|e| e.0 == k)
}
/// The value `aberration_red` (`aberration_blue`) that takes back a channel which lies so many pixels too far out at the corner of a picture of so many lines.
/// (The effect counts in pixels of a frame of 1080 lines.)
pub fn aberration(pixels: f64, lines: f64) -> f32 {
    (pixels * 1080.0 / lines / scale("aberration_red") as f64).round().clamp(-100.0, 100.0) as f32 + 0.0
}
/// The effect that a value belongs to.
fn of(k: &str) -> &'static str {
    ALL.iter().find(|e| e.0 == k).map_or("", |e| e.1)
}
/// It has, or gets, what these values are of.
pub(super) fn can(fx: &[Effect], values: &[(&String, &Value)]) -> bool {
    values.iter().filter(|v| HOW.contains(&v.0.as_str())).all(|(k, _)| fx.iter().any(|e| e.kind == of(k)) || values.iter().any(|v| !HOW.contains(&v.0.as_str()) && of(v.0) == of(k)))
}
/// `set` for one of several photos: how much more is said of what each has, and what is nothing to it is left out (unless `all` of them are so: then it is said).
pub(super) fn change(fx: &mut Vec<Effect>, ids: &[Id], values: &[(&String, &Value)], all: bool) -> Result<()> {
    let mut mine: Vec<(&String, Value)> = vec![];
    for v in values {
        if all || can(fx, &[*v]) || can(fx, values) {
            let (lo, hi) = range(v.0);
            mine.push((v.0, values::from(v.0, v.1, value(fx, v.0) as f64, (lo as f64, hi as f64))?))
        }
    }
    set(fx, ids, &mine.iter().map(|(k, x)| (*k, x)).collect::<Vec<_>>())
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
            if matches!(*kind, "dehaze" | "clarity") {
                e.params.set_f(s, "method", 1.0)?
            }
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
/// What the lens of a photo leaves at edges: red and blue as values, and where its middle lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lens {
    pub edges: [f32; 2],
    pub center: [f32; 2],
}
/// What lenses were found to leave at edges since Pounce began: of a camera, a lens at a focal length, and photos of a shape (the values are of their height).
/// What a lens leaves does not change: pressing Auto on one photo after another of it looks once (that develops a whole photo: two thirds of the time of Auto).
static LENSES: parking_lot::Mutex<std::collections::BTreeMap<String, Option<Lens>>> = parking_lot::Mutex::new(std::collections::BTreeMap::new());
static LOOKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// How often the edges that a lens leaves were looked for.
pub fn lenses_looked_at() -> usize {
    LOOKED.load(std::sync::atomic::Ordering::Relaxed)
}
/// What the lens of a photo leaves as it was found before for the same camera, lens, focal length and shape. None: it is to be looked for (also where one of those is
/// not known: then it is found each time).
pub(super) fn lens_known(m: &MediaItem, shape: (f64, f64)) -> Option<Option<Lens>> {
    LENSES.lock().get(&lens_key(m, shape)?).copied()
}
/// The same, found now: it is kept for the next photo of it.
pub(super) fn lens_found(m: &MediaItem, shape: (f64, f64), l: Option<Lens>) -> Option<Lens> {
    LOOKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Some(k) = lens_key(m, shape) {
        LENSES.lock().insert(k, l);
    }
    l
}
fn lens_key(m: &MediaItem, shape: (f64, f64)) -> Option<String> {
    let says = ["camera.model", "lens", "focal_length"].map(|k| m.info.meta.get(k).map_or("", |v| v.trim()));
    says.iter().all(|v| !v.is_empty()).then(|| format!("{}\n{}\n{}\n{}", says.join("\n"), shape.0.round(), shape.1.round(), shape.0 > shape.1))
}
const EDGES: [&str; 2] = ["aberration_red", "aberration_blue"];
impl Default for Lens {
    fn default() -> Lens {
        Lens { edges: [0.0; 2], center: [0.5; 2] }
    }
}
pub(super) fn lens(fx: &[Effect]) -> Lens {
    let at = fx.iter().find(|e| e.kind == "chromatic_correction").and_then(|e| Some((e, schema(&e.kind).ok()?))).and_then(|(e, s)| Some(e.params.get(s, s.find("center")?, Time::ZERO)));
    Lens { edges: EDGES.map(|k| value(fx, k)), center: at.map_or([0.5; 2], |c| [c[0], c[1]]) }
}
pub(super) fn put_lens(fx: &mut Vec<Effect>, ids: &[Id], l: &Lens) -> Result<()> {
    if l.edges == [0.0; 2] && !fx.iter().any(|e| e.kind == "chromatic_correction") {
        return Ok(());
    }
    let names = EDGES.map(str::to_string);
    let v = l.edges.map(|x| json!(x));
    set(fx, ids, &names.iter().zip(&v).collect::<Vec<_>>())?;
    match fx.iter_mut().find(|e| e.kind == "chromatic_correction") {
        Some(e) => e.params.set(schema("chromatic_correction")?, "center", [l.center[0], l.center[1], 0.0, 0.0], None),
        None => Ok(()),
    }
}
