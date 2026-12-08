//! Every table row the inspector, MCP, files and shaders rely on is well formed.
use pn_model::schemas::*;
use pn_model::{ParamSchema, ParamType};
use std::collections::BTreeSet;

fn snake(s: &str) -> bool { !s.is_empty() && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_') && s.as_bytes()[0].is_ascii_lowercase() }
fn check(s: &ParamSchema) {
    assert!(snake(s.id) && snake(s.category), "{}", s.id);
    assert!(!s.en.is_empty() && !s.zh.is_empty(), "{} needs both names", s.id);
    let mut ids = BTreeSet::new();
    for d in s.defs {
        let at = format!("{}.{}", s.id, d.id);
        assert!(snake(d.id) && ids.insert(d.id), "{at}: bad or duplicate id");
        assert!(!d.en.is_empty() && !d.zh.is_empty() && snake(d.group), "{at}: names");
        if d.ty == ParamType::Str { continue }
        assert!(d.min < d.max && d.smin < d.smax && d.smin >= d.min && d.smax <= d.max, "{at}: range");
        for c in &d.def[..d.ty.comps()] { assert!(*c >= d.min && *c <= d.max, "{at}: default outside limits") }
        assert_eq!(d.ty == ParamType::Choice, !d.choices.is_empty(), "{at}: choices");
        assert_eq!(d.choices.len(), d.choices.iter().collect::<BTreeSet<_>>().len(), "{at}: duplicate choice");
    }
}
/// Delivered presets of effects: of an effect that there is, values that it has and that are in their range, each other than as delivered.
#[test]
fn presets_of_effects_fit() {
    assert_eq!(FX_PRESETS.iter().map(|p| p.id).collect::<BTreeSet<_>>().len(), FX_PRESETS.len());
    for p in FX_PRESETS {
        let s = video_fx(p.fx()).unwrap_or_else(|| panic!("{}: no effect", p.id));
        assert!(p.id.split('/').count() == 2 && !p.en.is_empty() && !p.zh.is_empty() && !p.values.is_empty());
        for (id, v) in p.values {
            let d = s.defs.iter().find(|d| d.id == *id).unwrap_or_else(|| panic!("{}: no {id}", p.id));
            assert!(d.min <= *v && *v <= d.max, "{}: {id} {v}", p.id);
        }
        assert_eq!(fx_preset(p.id).map(|x| x.id), Some(p.id));
    }
    assert!(fx_preset("film_grain").is_none() && fx_preset("film_grain/none").is_none());
}
#[test]
fn tables_are_well_formed() {
    for (t, n) in [(VIDEO_FX, 94), (TRANSITIONS, 35), (GENERATORS, 17), (AUDIO_FX, 34)] {
        assert_eq!(t.len(), n);
        assert_eq!(t.iter().map(|s| s.id).collect::<BTreeSet<_>>().len(), n, "ids are unique");
        t.iter().for_each(check);
    }
    for s in [clip_video(), clip_audio(), track_audio(), node(), window(), layer(), transform_node(), title(), send(), vca()] { check(s) }
    for s in VIDEO_FX { assert_eq!(s.defs.last().map(|d| d.id), Some("mix"), "{} ends with mix", s.id) }
    for s in VIDEO_FX { assert_eq!(s.flags & fx_flags::GENERATIVE, 0) }
    for s in GENERATORS { assert_ne!(s.flags & fx_flags::GENERATIVE, 0) }
}
#[test]
fn required_ids_exist() {
    let t = |l: &[ParamSchema], ids: &str, params: &[(&str, &str)]| {
        for id in ids.split_whitespace() { assert!(l.iter().any(|s| s.id == id), "{id} missing") }
        for (id, want) in params {
            let s = l.iter().find(|s| s.id == *id).unwrap();
            assert_eq!(s.defs.iter().map(|d| d.id).collect::<Vec<_>>().join(" "), *want, "{id}");
        }
    };
    // every transition of pictures ends with how it runs and what stands in for missing media
    t(TRANSITIONS, "cross_dissolve additive_dissolve film_dissolve morph_cut", &[
        ("dip_to_color", "color out hold ease ease_from ease_to missing"), ("wipe", "angle softness border border_color ease ease_from ease_to missing"), ("iris", "shape center softness rotation reverse border border_color ease ease_from ease_to missing"), ("clock_wipe", "softness clockwise angle blades center border border_color ease ease_from ease_to missing"), ("barn_door", "angle softness reverse border border_color motion_blur ease ease_from ease_to missing"), ("push", "direction motion_blur ease ease_from ease_to missing"), ("slide", "direction motion_blur ease ease_from ease_to missing"), ("cover", "direction motion_blur ease ease_from ease_to missing"), ("zoom_blur", "amount center ease ease_from ease_to missing"), ("whip_pan", "direction amount ease ease_from ease_to missing"), ("blur_dissolve", "amount ease ease_from ease_to missing"), ("glitch", "amount ease ease_from ease_to missing"), ("luma_fade", "softness invert ease ease_from ease_to missing"), ("spin", "amount ease ease_from ease_to missing"), ("light_leak", "color amount ease ease_from ease_to missing"), ("film_burn", "amount ease ease_from ease_to missing"), ("cross_dissolve", "light ease ease_from ease_to missing"), ("flash", "color amount ease ease_from ease_to missing"), ("split", "axis motion_blur ease ease_from ease_to missing"), ("bands", "pattern count angle softness border border_color ease ease_from ease_to missing"), ("x_wipe", "softness reverse border border_color angle ease ease_from ease_to missing"), ("spiral_wipe", "turns clockwise softness center border border_color angle ease ease_from ease_to missing"), ("gradient_wipe", "pattern softness scale invert border border_color ease ease_from ease_to missing"), ("page_turn", "angle radius shadow ease ease_from ease_to missing"), ("cube", "direction shading ease ease_from ease_to missing"), ("flip", "direction shading ease ease_from ease_to missing"), ("matte_wipe", "media low high softness invert fit stretch border border_color ease ease_from ease_to missing"), ("shake", "amount frequency motion_blur ease ease_from ease_to missing"), ("film_strip", "direction frames motion_blur ease ease_from ease_to missing"), ("pixelate", "size ease ease_from ease_to missing"), ("additive_dissolve", "ease ease_from ease_to missing"), ("non_additive_dissolve", "ease ease_from ease_to missing"), ("morph_cut", "face_a face_b ease ease_from ease_to missing"), ("audio_fade", "curve"),
    ]);
    t(GENERATORS, "smpte_bars color_checker countdown", &[
        ("solid", "color"), ("gradient", "color_a color_b angle radial"), ("ramp", "steps"), ("checkerboard", "size a b"), ("noise", "scale speed contrast"), ("grid", "spacing width color"), ("zone_plate", "freq"), ("timecode", "size position"), ("smpte_bars", ""), ("ebu_bars", "level"), ("bt2111_bars", "signal"), ("palette", "count layout labels color1 color2 color3 color4 color5 color6 color7 color8"), ("tone", "hz level"), ("ltc", "level"), ("timer", "mode start format size position color weight plate"),
    ]);
    t(VIDEO_FX, "gaussian_blur box_blur directional_blur radial_blur zoom_blur vector_blur lens_blur tilt_shift sharpen unsharp_mask mosaic glow halation film_grain vignette chromatic_aberration lens_distortion light_rays edge_detect posterize mirror invert glitch scanlines chroma_key luma_key shape_mask mask drop_shadow border corner_pin camera_shake deband dehaze noise_reduction soft_focus film_look color_space_transform lut tint old_film flicker_removal warp kaleidoscope beauty gamut_compress sky_gradient background_fill", &[]);
    t(AUDIO_FX, "eq compressor gate limiter de_esser reverb delay noise_reduction filter pitch_shift chorus flanger distortion de_hum de_click leveler voice_enhance stereo_tool vocal_channel phaser tremolo vibrato voice_isolation convolution de_reverb de_clip de_plosive de_breath multiband soft_clip heard_through match_eq room_tone sample_repair", &[("convolution", "ir predelay length low_cut high_cut width normalize mix")]);
}
