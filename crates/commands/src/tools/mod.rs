//! Tool table. Order is stable (clients cache it).
mod analyze;
mod leaves;
mod attributes;
mod audio;
mod auto_key;
mod automate;
mod bins;
pub(crate) mod together_files;
mod burnins;
mod cache;
mod chart;
mod checkerboard;
pub mod by_code;
mod closeup;
pub mod color;
pub mod comp;
pub(crate) mod comp_code;
mod comp_more;
mod comp_own;
pub(crate) mod comp_space;
mod compare;
mod curves;
mod conform;
mod conform_more;
mod closed;
mod ocio;
mod daw;
mod trace;
mod trims;
pub(crate) mod decode;
mod assist;
mod diagnostics;
mod edit;
pub(crate) mod graphics;
mod title_data;
mod title_slots;
mod title_templates;
pub(crate) mod everyday;
/// Ready-made speed ramps: (part of the source, speed) of each.
pub use everyday::retime::PRESETS as RAMPS;
mod immersive;
mod index;
mod photo;
pub(crate) use photo::ending as photo_ending;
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
mod screen;
pub(crate) mod found;
pub(crate) mod listed;
pub use listed::{INSTRUCTIONS, instructed, more, says_the_name};
pub(crate) mod markers;
pub(crate) mod media;
mod match_look;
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
mod soundings;
mod snapshots;
mod usage;
pub(crate) mod templates;
mod variables;
pub(crate) mod story;
mod sounds;
pub(crate) mod render;
mod patch_movie;
mod speech;
pub mod spelling;
mod subtitles;
pub use subtitles::{look_of as subtitle_look_of, looks as subtitle_looks, own_look_of as subtitle_own_look_of, own_looks as subtitle_own_looks};
pub(crate) use subtitles::{burn_track, burnt};
mod texts;
mod sync;
mod takes;
mod transitions;
pub(crate) mod titles;
mod vfx;
mod view;
mod vision;
pub use pn_story::recipe::Recipe;
pub use story::{Run, bundled_recipes, own_recipes, reviews, runs, unread_recipes};
pub use graphics::shown as graphic;
pub use title_templates::{Listed as Template, Use as TemplateUse, listed as templates, transition_of as template_transition};
pub use vision::live::{Live, tracking};
pub mod plug;
use crate::*;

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
        ("photo", "export") => (false, false),
        ("photo", "list" | "get") | ("immersive", "view" | "get") => (true, true),
        // where the viewer of the app looks
        ("immersive", "viewer") => (false, true),
        ("conform", "edl") => (false, false),
        ("macro", "run") => (true, false),
        ("macro", "state" | "list" | "get") => (true, true),
        ("macro", _) => (false, false),
        ("review", "export" | "publish") => (false, false),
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
    matches!(tool, "project_package" | "project_manager" | "media_manage" | "report" | "review" | "still_export" | "photo")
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
