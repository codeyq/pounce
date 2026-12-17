//! Rows of the Photo page whose value is one number of `photo op=edit`: what each shows and what it is for, once for the tab that draws it and for a control of a device
//! that was taught it (`knob`).
use crate::photo_desk::{Has, alone, all, has, now, set};
use crate::session::Session;
use pn_commands::tools::{photo_blur, photo_hdr, photo_looks, photo_profile, photo_white};
use pn_model::schemas::{self, cv};
use pn_model::{Clip, MediaItem};
use pn_ui::i18n::tr;
use pn_ui::prelude::*;

pub(crate) struct Row {
    pub d: ParamDesc<'static>,
    pub has: Has,
    /// The photos without their group.
    pub alone: bool,
    /// Why it cannot be changed now.
    pub why: Option<&'static str>,
    /// What `photo op=edit` calls it, where that is another name.
    pub edits: &'static str,
    /// Of a list: what each entry is there.
    pub list: Option<Vec<serde_json::Value>>,
}
fn is_part(s: &Session) -> bool {
    s.target_node().and_then(|(k, n)| s.node(k, n)).is_some_and(pn_commands::tools::photo_parts::is_mask)
}
fn raw<'a>(s: &'a Session, c: &Clip) -> Option<&'a std::sync::Arc<MediaItem>> {
    s.f.p.media.get(&c.media).filter(|m| m.is_raw_photo())
}
/// The lens blur of a photo, or of its set.
fn blur(s: &Session, c: &Clip) -> photo_blur::Blur {
    match set(s, c).and_then(|g| s.f.p.groups.iter().find(|x| x.id == g)) {
        Some(g) => photo_blur::of(&g.fx),
        None => photo_blur::of(&c.fx),
    }
}
/// What turns, bends and straightens a photo: the value, its parameter of the clip and how many of it one is, how far it goes, and its unit.
const LIES: [(&str, &str, &str, usize, f32, f32, &str); 5] = [
    ("straighten", "photo.straighten", "rotation", cv::ROTATION, 1.0, 15.0, "°"),
    ("vertical", "photo.vertical", "pitch", cv::PITCH, 1.0, 30.0, "°"),
    ("horizontal", "photo.horizontal", "yaw", cv::YAW, 1.0, 30.0, "°"),
    ("distortion", "photo.distortion", "distort", cv::DISTORT, 100.0, 100.0, ""),
    ("edge_distortion", "photo.edge_distortion", "distort_edge", cv::DISTORT_EDGE, 100.0, 100.0, ""),
];
/// The address of the row, where that is a parameter of the clip.
pub(crate) fn addr(c: &Clip, key: &str) -> String {
    LIES.iter().find(|l| l.0 == key).map_or(String::new(), |l| format!("clip:{}.{}", c.id, l.2))
}
/// The row of this name, as it is for the photo that is looked at. None: it has none (a part of a photo has no profile, a picture of a camera no temperature in kelvin).
pub(crate) fn find(s: &Session, c: &Clip, key: &str) -> Option<Row> {
    use pn_commands::tools::photo_effects as fx;
    let row = |d: ParamDesc<'static>, has: Has, alone: bool| Some(Row { d, has, alone, why: None, edits: d.id, list: None });
    if let Some((k, name, _, at, by, most, unit)) = LIES.iter().find(|l| l.0 == key) {
        let d = ParamDesc::float(k, tr(name).text).range(-most, *most).def(0.0).unit(unit).decimals(if *most == 100.0 { 0 } else { 1 });
        let has = has(s, c, |x| x.video.f(schemas::clip_video(), *at, x.key_origin) * by);
        // (the photos of a set were taken with one lens; how each was held is its own)
        return row(d, has, !k.ends_with("distortion") || alone(s));
    }
    // (a part of the photo has none of the rest but what is of the lens)
    if is_part(s) && !key.starts_with("aberration_") && !key.ends_with("_fringe") && key != "raw_lens" {
        return None;
    }
    let alone = alone(s);
    match key {
        "profile_amount" => {
            raw(s, c)?;
            let (now, amount) = photo_profile::now(c);
            let none = photo_profile::Profile::Neutral;
            let d = ParamDesc::float("profile_amount", tr("photo.profile_amount").text).range(0.0, 200.0).def(100.0).decimals(0).unit("%");
            (now != none).then(|| row(d, has(s, c, |x| if photo_profile::now(x).0 == none { amount } else { photo_profile::now(x).1 } * 100.0), alone))?
        }
        "look_amount" => {
            let (now, mix) = photo_looks::now(c);
            let d = ParamDesc::float("look_amount", tr("photo.look_amount").text).range(0.0, 200.0).def(100.0).decimals(0).unit("%");
            (!now.is_empty()).then(|| row(d, has(s, c, |x| if photo_looks::now(x).0.is_empty() { mix } else { photo_looks::now(x).1 } * 100.0), alone))?
        }
        "raw_temperature" | "raw_tint" => {
            // the light for which camera RAW is developed
            let m = raw(s, c)?;
            let says = |k: &str| m.info.meta.get(k).and_then(|t| t.parse::<f32>().ok());
            let r = &m.decode.raw;
            let (k, t) = (says("raw.kelvin").unwrap_or(5500.0), says("raw.tint").unwrap_or(0.0));
            let names = pn_commands::tools::RAW_WHITE.map(crate::params::param_name);
            // what import evened in a set is where it begins
            let (k, t) = if photo_white::as_shot(&s.f.p, c) && r.kelvin != 0 { (r.kelvin as f32, (r.tint as f32 / 10.0).round()) } else { (k.round(), t.round()) };
            let i = (key == "raw_tint") as usize;
            // (what a camera developed has none: it says nothing of the others)
            let of = |x: &Clip| raw(s, x).map_or_else(|| photo_white::now(m)[i], |m| photo_white::now(m)[i]).round() as f32;
            let d = match i {
                0 => ParamDesc::float("raw_temperature", names[0]).soft(2000.0, 12_000.0).hard(2000.0, 50_000.0).def(k).decimals(0).unit("K"),
                _ => ParamDesc::float("raw_tint", names[1]).soft(-50.0, 50.0).hard(-150.0, 150.0).def(t).decimals(0),
            };
            row(d, has(s, c, of), alone)
        }
        "lens_blur" => {
            row(ParamDesc::float("lens_blur", tr("photo.lens_blur").text).range(0.0, 100.0).decimals(0), has(s, c, |x| blur(s, x).amount), alone)
        }
        // lists that are no names: how many blades an aperture has, whether the profile of the lens is used
        "lens_blur_blades" => {
            let of = |x: &Clip| photo_blur::BLADES.iter().position(|n| *n == blur(s, x).blades).unwrap_or(0) as f32;
            let d = ParamDesc::float("lens_blur_blades", tr("photo.lens_blur_blades").text);
            (blur(s, c).amount > 0.0).then(|| Row { d, has: has(s, c, of), alone, why: None, edits: "lens_blur_blades", list: Some(photo_blur::BLADES.iter().map(|n| serde_json::json!(n)).collect()) })
        }
        "raw_lens" => {
            raw(s, c).filter(|m| m.info.meta.get("raw.lens").is_none_or(|l| l != "no"))?;
            let has = has(s, c, |x| s.f.p.media.get(&x.media).is_some_and(|m| m.decode.raw.lens == Some(false)) as u8 as f32);
            let d = ParamDesc::float("raw_lens", tr("photo.raw_lens").text);
            Some(Row { d, has, alone, why: None, edits: "raw_lens", list: Some(vec!["auto".into(), "off".into()]) })
        }
        "hdr" | "hdr_amount" => {
            let has = has(s, c, |x| s.f.p.media.get(&x.media).map_or(0.0, |m| photo_hdr::now(x, m)));
            let d = match key {
                "hdr" => ParamDesc::bool("hdr", tr("photo.hdr").text),
                _ if has.most() <= 0.0 => return None,
                _ => ParamDesc::float("hdr_amount", tr("photo.hdr_amount").text).range(0.0, 200.0).def(100.0).decimals(0).unit("%"),
            };
            // (both rows are of one value)
            Some(Row { d, has, alone, why: photo_hdr::ends(c).then(|| tr("photo.hdr_ends").text), edits: "hdr", list: None })
        }
        "black_and_white" => row(ParamDesc::bool("black_and_white", tr("photo.black_and_white").text), has(s, c, |x| now(s, x, key)), alone),
        "aberration_red" | "aberration_blue" => {
            // (what import found in a photo is where they begin)
            let found = pn_engine::photos::likeness(c) && set(s, c).is_none();
            let has = has(s, c, |x| now(s, x, key));
            let (k, name) = if key == "aberration_red" { ("aberration_red", "photo.aberration_red") } else { ("aberration_blue", "photo.aberration_blue") };
            row(ParamDesc::float(k, tr(name).text).range(-100.0, 100.0).def(if found { has.now } else { 0.0 }).decimals(0), has, alone)
        }
        // one effect of the photo, or of its set, by one number
        _ => {
            let k = fx::ALL.iter().map(|e| e.0).find(|k| *k == key)?;
            let name = crate::photo_detail::STRINGS.iter().chain(crate::photo_frame::STRINGS).map(|e| e.0).find(|n| n.strip_prefix("photo.") == Some(k))?;
            // how sharpening works is what it would begin with while there is none: no value that somebody changed
            let how = matches!(k, "sharpening_radius" | "sharpening_masking");
            let (has, (least, most)) = (has(s, c, |x| if how && now(s, x, "sharpening") <= 0.0 { fx::usual(k) } else { now(s, x, k) }), fx::range(k));
            let d = ParamDesc::float(k, tr(name).text).range(least, most).def(fx::usual(k)).decimals(0);
            // (edges of a photo are a pixel or two wide)
            let d = if k == "sharpening_radius" { d.soft(least, 3.0).hard(least, most).decimals(1) } else { d };
            // how sharpening works is nothing without it: the rows stand beside the amount, and say so while there is none
            let first = how && crate::photo_desk::has(s, c, |x| now(s, x, "sharpening")).most() <= 0.0;
            Some(Row { d, has, alone, why: first.then(|| tr("photo.sharpening_first").text), edits: k, list: None })
        }
    }
}
/// The photos that a row changes.
pub(crate) fn ids(s: &Session, c: &Clip) -> Vec<String> {
    all(s, c).iter().map(|x| format!("clip:{}", x.id)).collect()
}
/// Values of the node of a photo that the page shows with a slider of its own. `part`: of a part of it.
pub(crate) fn shows(id: &str, comp: Option<usize>, part: bool) -> bool {
    let wheel = matches!(id, "log_shadow" | "log_mid" | "log_high" | "offset");
    crate::photo_light::LIGHT.contains(&id)
        || crate::photo_detail::NOISE.contains(&id)
        || matches!(id, "temp" | "tint" | "saturation" | "color_boost")
        // (the colour of a wheel is no number that could be turned)
        || wheel && comp == Some(3)
        || id.starts_with("slice_")
        || part && (crate::photo_detail::PART.contains(&id) || crate::photo_detail::PART_FX.contains(&id) || id == "mix" || id.starts_with("qual_"))
}
/// What a part of a photo, or the whole of it, has under the same name: a control that was taught one is for the other where that is looked at.
pub(crate) fn same(s: &Session, c: &Clip, name: &str) -> String {
    const PAIRS: [(&str, &str); 8] = [
        ("photo.sharpening", "node.sharpen"),
        ("photo.sharpening_radius", "node.sharpen_radius"),
        ("photo.texture", "node.texture"),
        ("photo.clarity", "node.clarity"),
        ("photo.dehaze", "node.dehaze"),
        ("photo.grain", "node.grain"),
        ("photo.raw_temperature", "node.temp"),
        ("photo.raw_tint", "node.tint"),
    ];
    let Some((photo, node)) = PAIRS.iter().find(|p| p.0 == name || p.1 == name) else { return name.into() };
    let white = node.ends_with(".temp") || node.ends_with(".tint");
    let whole = !is_part(s) && (!white || raw(s, c).is_some());
    if whole { photo } else { node }.to_string()
}
pub(crate) fn part(s: &Session) -> bool {
    is_part(s)
}
