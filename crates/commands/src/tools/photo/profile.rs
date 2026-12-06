//! How the colours of camera RAW are to look before anything is done to it: as the camera showed it (what op=auto fits), neutral, by the profile that its file holds, or by
//! that of a file that a person has (.dcp). Photos of a set have the same.
use super::white::units;
use super::*;
use pn_color::dcp;
use pn_model::PipelineMode;

/// The node of a photo whose profile is none: as light as with the one of its camera, known by its label.
pub(crate) const NEUTRAL: &str = pn_engine::photos::NEUTRAL;
pub(super) fn is(k: &str) -> bool {
    matches!(k, "profile" | "profile_amount")
}
/// By what a photo begins.
#[derive(Clone, Debug, PartialEq)]
pub enum Profile {
    Camera,
    Neutral,
    /// The file that holds it; that of a DNG is its own.
    File(String),
}
/// The profile that lies in a pipeline.
pub(super) fn of(q: &ColorPipeline) -> Option<&str> {
    (q.mode == PipelineMode::Lut && dcp::is(&q.lut)).then_some(&q.lut)
}
/// The profile of a photo and how much of it there is, 0 to 2.
pub fn now(c: &Clip) -> (Profile, f32) {
    let g = c.grade.as_deref();
    if let Some((f, q)) = g.and_then(|g| Some((of(&g.pipeline)?, &g.pipeline))) {
        return (Profile::File(f.into()), q.lut_mix);
    }
    match g.and_then(|g| g.nodes.iter().find(|n| n.label == sets::START)).filter(|n| n.enabled) {
        Some(n) => (Profile::Camera, n.params.f(schemas::node(), schemas::np::MIX, Time::ZERO)),
        None => (Profile::Neutral, 1.0),
    }
}
/// What a profile in a file is called, and the camera that it is for. None: the file holds none that does anything. (It is asked for with every frame of the page.)
fn known(path: &str) -> Option<(String, String)> {
    type Known = (String, Option<(String, String)>);
    static KNOWN: parking_lot::Mutex<Vec<Known>> = parking_lot::Mutex::new(vec![]);
    if let Some(x) = KNOWN.lock().iter().find(|x| x.0 == path) {
        return x.1.clone();
    }
    let name = dcp::is(path).then(|| dcp::Profile::open(std::path::Path::new(path)).ok()).flatten().filter(|p| p.looks()).map(|p| (p.name, p.camera));
    let mut k = KNOWN.lock();
    if k.len() > 500 {
        k.clear()
    }
    k.push((path.into(), name.clone()));
    name
}
pub fn name(path: &str) -> Option<String> {
    known(path).map(|k| k.0)
}
/// A profile in a file can be used for a photo: it is for its camera, or for any.
pub fn fits(path: &str, m: &MediaItem) -> bool {
    known(path).is_some_and(|k| k.1.is_empty() || like(&k.1, &sets::camera(m)))
}
fn asked(v: &Value, m: &MediaItem) -> Result<Profile> {
    let t = v.as_str().filter(|t| !t.is_empty()).unwrap_or(if v.is_null() { "camera" } else { "" });
    Ok(match t {
        "camera" => Profile::Camera,
        "neutral" => Profile::Neutral,
        "file" => {
            let local = dcp::is(&m.path) && dcp::Profile::open(std::path::Path::new(&m.path)).is_ok_and(|p| p.local);
            ensure!(!local, "profile: the one in '{}' is made for a picture that its camera lightened by places; Pounce does not read that map", m.name);
            ensure!(name(&m.path).is_some(), "profile: '{}' holds no profile of its own", m.name);
            Profile::File(m.path.clone())
        }
        "" => bail!("profile: {v} is none of camera, neutral, file (the one in the file of a photo), or the path of a camera profile (.dcp)"),
        p => {
            let p = color::lut_at(p)?;
            ensure!(dcp::is(&p), "profile: {p} is no camera profile (.dcp); look takes LUTs");
            let of = dcp::Profile::open(std::path::Path::new(&p))?;
            // (one that is for another camera would turn its colours elsewhere)
            let camera = sets::camera(m);
            if !of.camera.is_empty() && !like(&of.camera, &camera) {
                crate::value::warn(format!("'{}' is made for {}, and '{}' is of {camera}", of.name, of.camera, m.name))
            }
            Profile::File(p)
        }
    })
}
/// Two names of one camera: a DNG puts the maker first, and others put it twice or not at all.
fn like(a: &str, b: &str) -> bool {
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !matches!(*w, "corporation" | "inc" | "co" | "ltd" | "camera")).map(str::to_string).collect::<std::collections::HashSet<_>>();
    let (a, b) = (words(a), words(b));
    a.is_subset(&b) || b.is_subset(&a)
}
/// How much of its profile a photo has.
fn much(p: &mut Project, album: Id, clip: Id, a: f32) -> Result<()> {
    let c = p.seq(album).and_then(|s| s.clip(clip)).with_context(|| format!("clip:{clip}"))?;
    let of = now(c).0;
    ensure!(of != Profile::Neutral, "profile_amount: neutral is the light of '{}' as it is, and there is no more or less of it", c.name);
    if of == Profile::Camera {
        // (how light the photo is stays with every amount: it is no part of what there is more or less of)
        apart(p, album, clip, a != 1.0)?
    }
    ed::mutate_grade(p, album, clip, |g| {
        if of == Profile::Camera {
            g.nodes.iter_mut().filter(|n| n.label == sets::START).try_for_each(|n| n.params.set_f(schemas::node(), "mix", a))?
        } else {
            g.pipeline.lut_mix = a
        }
        Ok(())
    })
}
/// What another photo begins by, and as much of it; None: as photos come in. One that is made for another camera is not taken over.
pub(super) fn take(p: &mut Project, album: Id, clip: Id, of: Option<&(Profile, f32)>) -> Result<()> {
    let c = p.seq(album).and_then(|s| s.clip(clip)).with_context(|| format!("clip:{clip}"))?;
    let Some(m) = p.media.get(&c.media).filter(|m| m.is_raw_photo()) else { return Ok(()) };
    let (to, a) = of.cloned().unwrap_or((Profile::Camera, 1.0));
    let to = match to {
        // (of two files that hold theirs each has its own)
        Profile::File(f) if !f.to_lowercase().ends_with(".dcp") && name(&m.path).is_some() => Profile::File(m.path.clone()),
        Profile::File(f) if !fits(&f, m) => return Ok(()),
        Profile::Camera if sets::has(c, sets::START).is_none() => Profile::Neutral,
        to => to,
    };
    let was = now(c);
    if was != (to.clone(), a) {
        begin(p, album, clip, &to)?;
        if to != Profile::Neutral {
            much(p, album, clip, a)?
        }
    }
    Ok(())
}
pub(super) fn put(p: &mut Project, list: &[Photo], alone: bool, v: &serde_json::Map<String, Value>) -> Result<()> {
    if !v.keys().any(|k| is(k)) {
        return Ok(());
    }
    let amount = v.get("profile_amount");
    let a = values::By::of("profile_amount", amount)?.and_then(values::By::said);
    ensure!(a.is_none_or(|a| (0.0..=200.0).contains(&a)), "profile_amount {} is outside of 0..200", a.unwrap_or(0.0));
    // (of several photos those that have one)
    let some = v.get("profile").is_none() && list.iter().any(|x| now(&x.1).0 != Profile::Neutral);
    let mut any = false;
    for u in units(p, list, alone) {
        for (s, c0) in &u.photos {
            let m = p.media.get(&c0.media).cloned().with_context(|| format!("media:{}", c0.media))?;
            // (a JPEG beside its RAW was made by its camera already)
            if !m.is_raw_photo() {
                continue;
            }
            any = true;
            if let Some(x) = v.get("profile") {
                begin(p, s.id, c0.id, &asked(x, &m)?)?
            }
            if let Some(x) = amount.filter(|_| !some || now(c0).0 != Profile::Neutral) {
                let a = values::from("profile_amount", x, now(c0).1 as f64 * 100.0, (0.0, 200.0))?.as_f64().unwrap_or(100.0);
                much(p, s.id, c0.id, a as f32 / 100.0)?
            }
        }
    }
    ensure!(any, "profile is of camera RAW: the colours of these photos were made by their camera");
    Ok(())
}
fn stops(n: Option<&Node>) -> f32 {
    n.map_or(0.0, |n| n.params.float(schemas::node(), "exposure", Time::ZERO))
}
/// The light that a photo begins with is in the node of its camera, or (`yes`) in one before it.
fn apart(p: &mut Project, album: Id, clip: Id, yes: bool) -> Result<()> {
    let c = p.seq(album).and_then(|s| s.clip(clip)).with_context(|| format!("clip:{clip}"))?;
    let (start, neutral) = (sets::has(c, sets::START), sets::has(c, NEUTRAL));
    if yes == neutral.is_some() {
        return Ok(());
    }
    let light = stops(start.as_ref()) + stops(neutral.as_ref());
    sets::labelled(p, album, clip, sets::START, |n| n.params.set_f(schemas::node(), "exposure", if yes { 0.0 } else { light }))?;
    match neutral {
        None => sets::labelled(p, album, clip, NEUTRAL, |n| n.params.set_f(schemas::node(), "exposure", light)),
        Some(n) => ed::remove_node(p, album, clip, n.id),
    }
}
/// What a photo begins by. All that a person did to it stays.
pub(super) fn begin(p: &mut Project, album: Id, clip: Id, to: &Profile) -> Result<()> {
    let c = p.seq(album).and_then(|s| s.clip(clip)).with_context(|| format!("clip:{clip}"))?;
    let start = sets::has(c, sets::START);
    ensure!(start.is_some() || *to != Profile::Camera, "profile: nobody looked yet at what the camera made of '{}': photo(op=auto, ids)", c.name);
    let same = now(c).0 == *to;
    if same && *to == Profile::Camera {
        return Ok(());
    }
    // (with the camera's again it is one node)
    let start = start.is_some();
    if start {
        apart(p, album, clip, false)?
    }
    ed::mutate_grade(p, album, clip, |g| {
        for n in g.nodes.iter_mut().filter(|n| n.label == sets::START) {
            n.enabled = *to == Profile::Camera;
            if !same {
                n.params.reset("mix")
            }
        }
        let q = &mut g.pipeline;
        let look = (q.look.clone(), q.look_mix);
        match to {
            Profile::File(f) if !same => *q = ColorPipeline { mode: PipelineMode::Lut, lut: f.clone(), lut_input: dcp::INPUT.into(), lut_output: dcp::OUTPUT.into(), look: look.0, look_mix: look.1, hdr: q.hdr, ..Default::default() },
            Profile::File(_) => (),
            _ if dcp::is(&q.lut) => *q = ColorPipeline { look: look.0, look_mix: look.1, hdr: q.hdr, ..Default::default() },
            _ => (),
        }
        Ok(())
    })?;
    if *to == Profile::Neutral && start { apart(p, album, clip, true) } else { Ok(()) }
}
