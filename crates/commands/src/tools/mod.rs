//! Tool table. Order is stable (clients cache it).
mod analyze;
mod align_frame;
mod leaves;
pub(crate) mod lut_table;
mod attributes;
mod audio;
mod auto_key;
mod automate;
mod away;
mod bins;
pub(crate) mod together_files;
mod burnins;
mod cache;
pub mod calibrate;
mod capture;
mod cards;
mod live_grade;
mod tether;
mod amf;
mod chapter_bar;
mod chart;
mod checkerboard;
pub mod by_code;
mod closeup;
pub mod color;
pub mod comp;
pub(crate) mod comp_code;
mod comp_io;
mod comp_more;
mod comp_own;
pub(crate) mod comp_space;
mod compare;
mod curves;
mod dolby;
mod dynamic_hdr;
mod conform;
mod conform_more;
mod closed;
mod ocio;
mod daw;
pub(crate) mod device;
mod video_out;
mod trace;
mod trims;
pub(crate) mod decode;
pub mod deliver;
mod assist;
mod diagnostics;
mod edit;
pub(crate) mod graphics;
mod title_data;
mod title_slots;
mod title_templates;
mod ograf;
pub(crate) mod everyday;
/// Ready-made speed ramps: (part of the source, speed) of each.
pub use everyday::retime::PRESETS as RAMPS;
pub use title_data::strange as strange_tables;
pub use tether::{Goes as TetherGoes, goes as tether_goes};
mod immersive;
pub mod hook;
mod index;
mod before_after;
mod flight;
mod introduce;
mod live_photo;
mod score;
mod photo;
pub(crate) use manage::{goes as manage_goes, place as manage_to};
pub(crate) use photo::ending as photo_ending;
pub(crate) use photo::made_of_a_photo as photo_made;
pub(crate) use photo::out::presets as photo_presets;
pub(crate) use photo::{PASS as IN_PARTS, later::{in_films as photos_in_films, wait as photos_begun}};
pub(crate) use models::replaces as network_of_the_person;
pub(crate) use render::{any_replaces as render_replaces, carried as render_carried, saved as render_saved, written as render_written};
pub use render::{hooks_of_person, replaced as jobs_replace};
pub use speech::{As, HeardAs};
use photo::named as photo_named;
pub use photo::{border as photo_border, collage as photo_collage, document as photo_document, look_of as photo_look, bytes as photo_bytes, part as photo_part, kept as photo_kept, room as photo_room, shown as photo_shown, whole as photo_whole};
pub use photo::blur as photo_blur;
pub use photo::effects as photo_effects;
pub use photo::hdr as photo_hdr;
pub use photo::negative as photo_negative;
pub use photo::parts as photo_parts;
pub use photo::repair as photo_repair;
pub use photo::copy as photo_copy;
pub use photo::cull as photo_cull;
pub use photo::pairs as photo_pairs;
pub use photo::past as photo_past;
pub use photo::print as photo_print;
pub use photo::proof as photo_proof;
pub use photo::out as photo_out;
pub use photo::queued::{draft_for as job_draft, name_of as photo_job_name, preset_of as photo_job_preset};
pub use photo::merge as photo_merge;
pub use photo::cull::Facts as PhotoFacts;
pub use photo::{follow as photo_follow, like as photo_like, moved as photo_moved, point as photo_point, profile as photo_profile, upright as photo_upright, looks as photo_looks, values as photo_values, white as photo_white};
/// What the temperature and the tint of camera RAW are called, in English and Chinese.
pub const RAW_WHITE: [&pn_model::ParamDef; 2] = [&decode::KELVIN, &decode::TINT];
mod ingest;
mod inplace;
pub(crate) mod interchange;
mod collage;
mod library;
pub(crate) mod macros;
pub mod luts;
mod manage;
mod manager;
mod layers;
mod light;
mod models;
pub use models::ENDING as NETWORK_PACKAGE;
mod face_age;
mod styles;
pub use face_age::NOTICE as FACE_AGE_NOTICE;
mod screen;
pub mod script;
pub(crate) mod generate;
pub mod replays;
pub(crate) mod found;
pub(crate) mod listed;
pub use listed::{INSTRUCTIONS, instructed, more, says_the_name};
pub(crate) mod markers;
pub(crate) mod media;
mod match_look;
pub mod machine;
mod meta;
pub(crate) mod mixer;
pub(crate) mod room;
mod multicam;
pub mod objects;
mod packages;
mod palette;
pub(crate) mod places;
pub mod params;
pub mod grade_ripple;
mod pickers;
mod pictures;
pub mod pixel;
mod patch;
mod plugins;
pub(crate) mod openfx;
mod points;
mod produce;
mod presets;
mod project;
pub mod prefs;
pub mod settings_files;
pub(crate) mod record;
mod proxies;
pub mod release;
mod repair;
mod review;
mod scope_more;
mod differ;
mod formulas;
mod frame_own;
mod key_tables;
pub mod node_presets;
mod shared_nodes;
pub mod shape_keys;
pub mod warp;
pub(crate) mod warp_marks;
pub(crate) mod matching;
pub(crate) mod samples;
mod folders;
pub mod sizing;
mod sheet;
mod sound_kinds;
mod adr;
mod foley;
mod adm;
mod field_mix;
mod voices;
mod separate;
mod ltc;
mod soundings;
mod snapshots;
mod usage;
pub(crate) mod templates;
mod variables;
pub(crate) mod story;
mod punch;
mod pulse;
mod sounds;
pub(crate) mod render;
mod patch_movie;
mod spectrum;
mod speech;
pub mod spelling;
mod subtitles;
pub use subtitles::{look_of as subtitle_look_of, looks as subtitle_looks, own_look_of as subtitle_own_look_of, own_looks as subtitle_own_looks};
pub(crate) use subtitles::{burn_track, burnt};
mod texts;
mod sync;
mod switcher;
mod takes;
mod transitions;
pub(crate) mod titles;
pub(crate) mod vfx;
mod view;
mod vision;
pub use pn_story::recipe::Recipe;
pub use story::{Run, bundled_recipes, own_recipes, reviews, runs, unread_recipes};
pub(crate) use story::{recipe_hash, recipe_of_the_person, recipes_forgotten};
pub use graphics::shown as graphic;
pub use title_templates::{Listed as Template, Use as TemplateUse, listed as templates, transition_of as template_transition};
pub use vision::live::{Live, tracking};
pub use vision::review_tile;
pub mod plug;
use crate::*;

/// Those that this version has: what is listed, and what there is help for.
pub fn there() -> impl Iterator<Item = &'static ToolDef> {
    static NETWORKS: std::sync::OnceLock<ToolDef> = std::sync::OnceLock::new();
    static SCRIPTS: std::sync::OnceLock<ToolDef> = std::sync::OnceLock::new();
    let (providers, panels) = (!doors::held(doors::Door::Providers), !doors::held(doors::Door::Panels));
    all().iter().filter(|t| !doors::held_tool(t.name)).map(move |t| match t.name {
        "model" if !providers => NETWORKS.get_or_init(models::networks),
        "script" if !panels => SCRIPTS.get_or_init(script::without_panels),
        _ => t,
    })
}
pub fn all() -> &'static [ToolDef] {
    static T: std::sync::OnceLock<Vec<ToolDef>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut v = vec![];
        for f in [
            meta::tools as fn() -> Vec<ToolDef>,
            project::tools,
            media::tools,
            release::tools,
            prefs::tools,
            assist::tools,
            diagnostics::tools,
            analyze::tools,
            vision::tools,
            edit::tools,
            everyday::tools,
            params::tools,
            sizing::tools,
            subtitles::tools,
            speech::tools,
            audio::tools,
            mixer::tools,
            room::tools,
            automate::tools,
            record::tools,
            plugins::tools,
            sounds::tools,
            color::tools,
            view::tools,
            render::tools,
            presets::tools,
            light::tools,
            models::tools,
            texts::tools,
            cache::tools,
            inplace::tools,
            interchange::tools,
            library::tools,
            // projects and what travels between them
            packages::tools,
            snapshots::tools,
            differ::tools,
            repair::tools,
            variables::tools,
            manager::tools,
            templates::tools,
            places::tools,
            usage::tools,
            bins::tools,
            manage::tools,
            index::tools,
            review::tools,
            macros::tools,
            conform::tools,
            vfx::tools,
            index::help_tools,
            story::tools,
            sync::tools,
            multicam::tools,
            takes::tools,
            comp::tools,
            graphics::tools,
            immersive::tools,
            photo::tools,
            device::tools,
            hook::tools,
            script::tools,
            away::tools,
            deliver::tools,
            capture::tools,
            openfx::tools,
        ] {
            v.extend(f())
        }
        v
    })
}
pub use index::{clip_answers, event_is};
pub use macros::steps_of as macro_steps;
pub use snapshots::keep_changed;
/// (can be rehearsed, can be taken back with a batch) of the tools that work outside of the project; None = the general rule.
pub(crate) fn outside(tool: &str, op: &str) -> Option<(bool, bool)> {
    if let Some(r) = everyday::outside(tool, op) {
        return Some(r);
    }
    Some(match (tool, op) {
        ("project_package", "contents") => (true, true),
        ("project_package", "merge" | "return") => (true, false),
        ("project_package", _) => (false, false),
        ("snapshot", "branch") | ("timeline_backup", "keep") => (false, false),
        ("project_manager", "list" | "info" | "library_list") | ("project_template", "list" | "preset_list") | ("media_location", "get" | "check") => (true, true),
        ("project_template", "preset_apply") | ("media_location", "set" | "apply") => (true, true),
        ("help", op) => (op != "write", op != "write"),
        ("photo", "export" | "sidecar_write" | "print" | "collage" | "tiles" | "gallery" | "document" | "cutout") => (false, false),
        ("photo", "merge" | "denoise" | "enlarge") => (true, false),
        ("photo", "export_save" | "export_remove") => (true, false),
        ("photo", "list" | "get" | "export_look" | "export_presets" | "incoming" | "sharpest" | "proof" | "history") | ("immersive", "view" | "get" | "author") => (true, true),
        // where the viewer of the app looks
        ("immersive", "viewer") => (false, true),
        ("conform", "edl") => (false, false),
        ("device", "list" | "state") => (true, true),
        ("device", _) => (false, false),
        ("chat", "state") => (true, true),
        ("chat", _) => (false, false),
        ("capture", "state" | "devices") => (true, true),
        ("capture", "mark" | "replay") => (true, true),
        ("capture", "live_grade" | "tether" | "cards" | "deck" | "batch") => (false, false),
        ("capture", "record") => (true, false),
        ("capture", _) => (false, false),
        ("remote", "state") => (true, true),
        ("remote", _) => (true, false),
        ("script", "list" | "get" | "examples" | "intents") => (true, true),
        ("script", _) => (true, false),
        ("hook", "list" | "log") => (true, true),
        // what it would be is said
        ("hook", _) => (true, false),
        ("macro", "run") => (true, false),
        ("macro", "state" | "list" | "get") => (true, true),
        ("macro", _) => (false, false),
        ("review", "export" | "publish") => (false, false),
        // keys of films, jobs in a shared folder, this Mac's word to render for it, comments in a folder that others see: files outside of the project
        ("deliver", "credentials" | "upload" | "nodes") => (true, true),
        ("deliver", _) | ("review", "sync") => (false, false),
        ("report", "lists") => (true, true),
        ("report", _) => (false, false),
        ("media_manage", "plan" | "verify" | "ingest_presets") => (true, true),
        // what is moved, or copied, is said before
        ("media_manage", "move" | "clone" | "ingest") | ("project_manager", "rename" | "move" | "trash" | "restore") => (true, false),
        ("media_manage", _) => (false, false),
        ("keywords", "list" | "suggest") | ("shared_bin", "list") => (true, true),
        ("keywords", "add" | "remove" | "favourite") | ("shared_bin", "create" | "add" | "remove" | "delete") => (false, false),
        ("keywords", "rename" | "apply") => (true, false),
        ("project_manager" | "project_template" | "media_location", _) => (false, false),
        _ => return None,
    })
}
/// May run longer than a client waits.
pub(crate) fn slow(tool: &str) -> bool {
    matches!(tool, "project_package" | "project_manager" | "media_manage" | "report" | "review" | "still_export" | "photo" | "script")
}
/// A call of a tool that is quick otherwise: the digest of a package is that of every byte of it.
/// What a call of `model op=generate` would make, for how much and of what: for the window, before anybody presses.
pub fn generated(app: &App, a: &Value) -> Result<crate::providers::Asked> {
    generate::preview(app, a)
}
/// A provider that a call runs, as somebody is asked about it before.
pub(crate) fn asks_provider(app: &App, tool: &str, a: &Value) -> Option<crate::providers::Asked> {
    if tool == "model" { generate::asks(app, a) } else { review::asks(a) }
}
pub(crate) fn slow_call(tool: &str, a: &Value) -> bool {
    // (a program of somebody else's that asks a service)
    if matches!((tool, a["op"].as_str().unwrap_or("")), ("model", "generate") | ("review", "sync")) {
        return true;
    }
    tool == "render" && a["op"] == "validate" && a["path"].as_str().is_some_and(|p| ["ASSETMAP.xml", "ASSETMAP"].iter().any(|n| pn_base::abs_path(p).join(n).is_file()))
}
// ---- schema helpers
pub(crate) fn obj(props: Value) -> Value {
    json!({"type": "object", "properties": props})
}
pub(crate) fn req(mut s: Value, r: &[&str]) -> Value {
    s["required"] = json!(r);
    s
}
pub(crate) fn st(d: &str) -> Value {
    json!({"type": "string", "description": d})
}
/// An argument that carries what is the person's alone (JSON Schema's `writeOnly`): whatever keeps what was called masks it (`secrets::masked`).
pub(crate) fn secret(d: &str) -> Value {
    json!({"type": "string", "description": d, "writeOnly": true})
}
pub(crate) fn num(d: &str) -> Value {
    json!({"type": "number", "description": d})
}
pub(crate) fn int(d: &str) -> Value {
    json!({"type": "integer", "description": d})
}
pub(crate) fn boolean(d: &str) -> Value {
    json!({"type": "boolean", "description": d})
}
pub(crate) fn en(v: &[&str], d: &str) -> Value {
    json!({"type": "string", "enum": v, "description": d})
}
pub(crate) fn strs(d: &str) -> Value {
    json!({"type": "array", "items": {"type": "string"}, "description": d})
}
pub(crate) fn nums(d: &str) -> Value {
    json!({"type": "array", "items": {"type": "number"}, "description": d})
}
pub(crate) fn ints(d: &str) -> Value {
    json!({"type": "array", "items": {"type": "integer"}, "description": d})
}
pub(crate) fn free(d: &str) -> Value {
    json!({"type": "object", "description": d, "additionalProperties": true})
}
pub(crate) fn objs(d: &str) -> Value {
    json!({"type": "array", "items": {"type": "object", "additionalProperties": true}, "description": d})
}
pub(crate) fn time_s() -> Value {
    st(
        "Timeline time: \"4.5\" s, \"120f\", \"00:00:04:12\", \"playhead\", \"end\", \"marker:name\", \"clip:12.end\", \"+12f\" (all: app_info topic=time).",
    )
}
pub(crate) fn dur_s(d: &str) -> Value {
    st(&format!("{d} Seconds (\"1.5\"), frames (\"36f\") or timecode."))
}
pub(crate) fn clips_s() -> Value {
    strs(
        "Clip ids (\"clip:12\") or selectors (all, selected, under_playhead, current, track:V1, name:x, media:7, camera:sony, space:nlog, kind:title, graded, from:10, to:20, dur>2s; 'and', 'or', 'not').",
    )
}
pub(crate) fn tl_s() -> Value {
    st("Timeline id or name; default: the active timeline.")
}
pub(crate) fn force_s() -> Value {
    boolean("Also when nothing is left of a timeline that a compound shows.")
}
pub(crate) struct D {
    pub name: &'static str,
    pub title: &'static str,
    pub zh: &'static str,
    pub desc: &'static str,
    pub core: bool,
    pub ro: bool,
    pub destr: bool,
    pub idem: bool,
    pub ops: &'static [&'static str],
    pub schema: fn() -> Value,
    pub run: Handler,
}
impl From<D> for ToolDef {
    fn from(d: D) -> ToolDef {
        ToolDef {
            name: d.name,
            title: d.title,
            title_zh: d.zh,
            desc: d.desc,
            core: d.core,
            read_only: d.ro,
            destructive: d.destr,
            idempotent: d.idem,
            ops: d.ops,
            schema: d.schema,
            run: d.run,
        }
    }
}
pub(crate) fn cid(i: Id) -> String {
    format!("clip:{i}")
}
pub(crate) fn mid(i: Id) -> String {
    format!("media:{i}")
}
pub(crate) fn with(mut base: Value, extra: Value) -> Value {
    if let (Some(b), Some(e)) = (base.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            b.insert(k.clone(), v.clone());
        }
    }
    base
}
