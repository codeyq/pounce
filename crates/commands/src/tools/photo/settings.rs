//! What can be done to a photo, said once: every setting and the group that it belongs to, as the tabs of the page have them. What is pasted, what goes back, what was
//! before and what counts as edited ask this list; a setting that is in none of the groups fails the test below.
use super::*;
use pn_model::Develop;

/// Groups of settings. Those before `frame` go along unless it is said which.
pub const PARTS: &[&str] = &["light", "color", "detail", "effects", "lens", "masks", "frame", "repair"];
pub(super) const USUAL: usize = 6;

/// What is of the one photo that it was done to, whoever it is developed with: values of `photo op=edit`.
pub(super) const OF_ONE: [&str; 12] = ["crop", "aspect", "compose", "straighten", "flip_h", "flip_v", "turn", "upright", "vertical", "horizontal", "distortion", "edge_distortion"];
/// Of them, what is done about the lens: the photos of a set were taken with one.
pub(super) const LENS: [&str; 2] = ["distortion", "edge_distortion"];
/// How camera RAW is developed, as far as it is seen. (What is not here says how its file is read: size, space, gamut.)
pub(super) const RAW: [(&str, &str); 9] = [
    ("raw_exposure", "light"),
    ("raw_iso", "light"),
    ("raw_highlights", "light"),
    ("raw_temperature", "color"),
    ("raw_tint", "color"),
    ("raw_noise", "detail"),
    ("raw_sharpness", "detail"),
    ("raw_demosaic", "detail"),
    ("raw_lens", "lens"),
];
/// Parameters of a node: some by name, the others with their section.
pub fn of_node(id: &str) -> Option<&'static str> {
    Some(match (id, schemas::node().def(id)?.group) {
        ("exposure" | "contrast" | "pivot" | "highlights" | "shadows" | "whites" | "blacks" | "keep_ends" | "keep_hue" | "tone_seen" | "mid_detail", _) => "light",
        ("temp" | "tint" | "saturation" | "hue" | "color_boost" | "spare_skin" | "lum_mix", _) => "color",
        (_, "hdr" | "curves" | "shapes" | "softclip") => "light",
        (_, "wheels" | "log" | "mixer" | "slice" | "warp" | "lut") => "color",
        (_, "detail" | "nr") => "detail",
        // where a node works, and how much of it there is
        (_, "qualifier" | "key") => "masks",
        (_, "sizing") => "effects",
        _ => return None,
    })
}
/// Effects over the picture: some by name, the others with their kind.
pub fn of_effect(kind: &str) -> Option<&'static str> {
    Some(match (kind, schemas::video_fx(kind).map_or("", |s| s.category)) {
        ("retouch" | "remove" | "patch" | "dust" | "dead_pixels" | "repair_frame", _) => "repair",
        ("lens_distortion" | "chromatic_correction", _) => "lens",
        ("clarity" | "dehaze" | "noise_reduction" | "deband", _) | (_, "sharpen") => "detail",
        ("beauty" | "face" | "face_age" | "flicker_removal", _) => "effects",
        (_, "color") => "color",
        (_, "blur" | "stylize" | "light" | "film" | "distort" | "matte" | "art" | "time") => "effects",
        (_, "restore") => return None,
        // (of plug-ins)
        _ => "effects",
    })
}
/// How a photo lies in its album, and what else its clip has.
pub fn of_clip(id: &str) -> Option<&'static str> {
    Some(match (id, schemas::clip_video().def(id)?.group) {
        // (how its frame is filled is the album's)
        ("fit", _) => return None,
        (_, "crop" | "transform" | "input_sizing" | "sphere") => "frame",
        ("distort" | "distort_edge", _) => "lens",
        (_, "upscale") => "detail",
        (_, "composite" | "lens" | "stabilization" | "eyes" | "cinematic") => "effects",
        _ => return None,
    })
}
/// A value of `photo op=edit`. None: a photo has no such thing.
pub fn of_value(k: &str) -> Option<&'static str> {
    match k {
        "distortion" | "edge_distortion" => Some("lens"),
        "white_balance" => Some("color"),
        k if OF_ONE.contains(&k) => Some("frame"),
        k if hdr::is(k) => Some("light"),
        k if blur::is(k) => Some("effects"),
        k if looks::is(k) || profile::is(k) || values::is(k) => Some("color"),
        k if decode::is_raw(k) => RAW.iter().find(|r| r.0 == k).map(|r| r.1),
        k => match effects::ALL.iter().find(|e| e.0 == k) {
            Some(e) => of_effect(e.1),
            None => of_node(k),
        },
    }
}
/// What a photo began with: it is nothing that a person did.
pub(super) fn began(n: &Node) -> bool {
    n.label == sets::START || n.label == sets::EVEN || n.label == profile::NEUTRAL
}
/// What is known of a file whose camera showed it in black and white.
pub(super) const GREY: &str = "raw.grey";
pub(super) fn grey(p: &Project, c: &Clip) -> bool {
    p.media.get(&c.media).is_some_and(|m| m.info.meta.contains_key(GREY))
}
/// The groups that a node changes something of.
pub(super) fn of_this(n: &Node) -> Vec<&'static str> {
    if began(n) {
        return vec![];
    }
    if point::is_point(n) {
        return vec!["color"];
    }
    if parts::is_mask(n) {
        return vec!["masks"];
    }
    match n.kind {
        NodeType::Corrector => {}
        NodeType::Fx => return of_effect(&n.fx).into_iter().collect(),
        _ => return vec!["color"],
    }
    let mut v: Vec<&str> = n.params.iter().filter_map(|x| of_node(&x.id)).filter(|g| *g != "masks").collect();
    if n.curves != Curves::default() || !n.shapes.is_empty() {
        v.push("light")
    }
    if !n.lut.is_empty() || !n.warp.is_empty() {
        v.push("color")
    }
    v
}
/// The groups of settings that something was done to, by itself or with the set of a photo. Empty: it is as it came in.
pub fn touched(p: &Project, c: &Clip) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = vec![];
    let set = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
    let graphs = c.grade.iter().chain(set.iter().flat_map(|g| g.pre.iter().chain(&g.post)));
    for g in graphs {
        v.extend(g.nodes.iter().flat_map(of_this));
        if (ColorPipeline { hdr: None, ..g.pipeline.clone() }) != ColorPipeline::default() {
            v.push("color")
        }
        if g.pipeline.hdr.is_some() {
            v.push("light")
        }
    }
    if sets::has(c, sets::START).is_some() && profile::now(c) != (profile::Profile::Camera, 1.0) {
        v.push("color")
    }
    let fx = c.fx.iter().filter(|e| !sets::began(c, e)).chain(set.into_iter().flat_map(|g| &g.fx)).filter(|e| e.kind != "monochrome" || !grey(p, c));
    v.extend(fx.filter_map(|e| of_effect(&e.kind)));
    v.extend(c.video.iter().filter_map(|x| of_clip(&x.id)));
    if let Some(m) = p.media.get(&c.media).filter(|m| m.info.is_still()) {
        if m.decode.turn != 0 {
            v.push("frame")
        }
        let (d, plain) = (&m.decode.raw, Develop::default());
        if *d != plain && m.is_raw_photo() {
            let white = !white::as_shot(p, c);
            let is = |k: &str| if matches!(k, "raw_temperature" | "raw_tint") { white } else { decode::developed(d, k) != decode::developed(&plain, k) };
            v.extend(RAW.iter().filter(|r| is(r.0)).map(|r| r.1))
        }
    }
    v.sort_by_key(|g| PARTS.iter().position(|p| p == g));
    v.dedup();
    v
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Every setting is in a group: who adds one says in which, or this is red.
    #[test]
    fn every_setting_has_a_group() {
        let mut none: Vec<String> = vec![];
        let mut ask = |what: &str, id: &str, g: Option<&'static str>| match g {
            Some(g) => assert!(PARTS.contains(&g), "{g}"),
            None => none.push(format!("{what} {id}")),
        };
        schemas::node().defs.iter().for_each(|d| ask("node", d.id, of_node(d.id)));
        schemas::VIDEO_FX.iter().for_each(|s| ask("effect", s.id, of_effect(s.id)));
        schemas::clip_video().defs.iter().filter(|d| d.id != "fit").for_each(|d| ask("clip", d.id, of_clip(d.id)));
        decode::RAW.iter().filter(|d| !["raw_space", "raw_gamut", "raw_size"].contains(&d.id)).for_each(|d| ask("RAW", d.id, of_value(d.id)));
        let values = values::all().chain(effects::ALL.iter().map(|e| e.0.to_string())).chain(OF_ONE.map(str::to_string)).chain(["hdr", "lens_blur", "lens_blur_focus", "lens_blur_blades", "white_balance", "look", "look_amount", "profile", "profile_amount"].map(str::to_string));
        values.for_each(|k| ask("value", &k, of_value(&k)));
        assert!(none.is_empty(), "in no group: {none:#?}");
        assert_eq!(of_value("brightness"), None);
    }
    /// They stand in the tab of their group.
    #[test]
    fn groups_are_those_of_the_tabs() {
        for (g, all) in [
            ("light", &["hdr", "exposure", "contrast", "highlights", "shadows", "whites", "blacks", "mid_detail", "raw_exposure", "curve_mix"][..]),
            ("color", &["temp", "tint", "white_balance", "raw_temperature", "color_boost", "saturation", "black_and_white", "look", "purple_hue", "red_saturation", "grading_balance", "log_shadow"]),
            ("detail", &["sharpening", "sharpening_radius", "texture", "clarity", "dehaze", "nr_luma", "nr_chroma", "raw_noise"]),
            ("effects", &["vignette", "grain", "lens_blur"]),
            ("lens", &["distortion", "edge_distortion", "raw_lens", "purple_fringe", "aberration_red"]),
            ("frame", &["crop", "straighten", "turn", "flip_h", "vertical"]),
        ] {
            all.iter().for_each(|k| assert_eq!(of_value(k), Some(g), "{k}"))
        }
        assert_eq!((of_effect("retouch"), of_clip("crop"), of_clip("pitch"), of_clip("distort")), (Some("repair"), Some("frame"), Some("frame"), Some("lens")));
        assert_eq!(of_clip("distort_edge"), Some("lens"));
    }
}
