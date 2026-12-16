//! Argument checking for every tool against its schema, with the rules of the MCP layer (`pn_mcp::schema::coerce`; a test keeps both in
//! step): what is unambiguous is converted, everything else is refused with words.
use serde_json::{Map, Value, json};

/// What a number may be, for every argument that is one ("*": wherever it is called that). Part of every full schema, so that a number outside
/// is refused with the range and never turned into another one. A test fails when an argument is missing here.
const RANGES: &[(&str, &str, f64, f64)] = &[
    ("comp", "pressure", 0.0, 1.0),
    ("audio_process", "order", 1.0, 3.0),
    ("comp", "at_xy", 0.0, 1.0),
    ("comp", "range", -1e9, 1e9),
    ("comp", "rect", -1e6, 1e6),
    ("comp", "place", 0.0, 1e5),
    ("comp", "number", 1.0, 1000.0),
    ("*", "expect_rev", 0.0, 9e15),
    ("chat", "turn", 0.0, 9e15),
    ("chat", "message", 0.0, 9e15),
    ("chat", "place", 0.0, 1000.0),
    ("scope_read", "region", 0.0, 1.0),
    ("grade", "columns", 2.0, 40.0),
    ("place", "scale", 1.05, 4.0),
    ("place", "point", 0.0, 1.0),
    // places in lists: the command says what there is ("index must be 0 to 3, not -5"), here is only what can be read
    ("*", "index", -1e5, 1e5),
    ("*", "limit", 1.0, 5000.0),
    ("media_get", "limit", 1.0, 1000.0),
    ("media_import", "wait", 0.0, 3600.0),
    ("media_get", "offset", 0.0, 1e6),
    ("media_get", "bins", 1.0, 200.0),
    // far past the end is the end: first and last
    ("*", "by", -4e12, 4e12),
    ("history", "count", 1.0, 1000.0),
    ("history", "step", 1.0, 1000.0),
    ("grade_version", "to", -1e5, 1e5),
    ("grade_version", "step", -1e5, 1e5),
    ("grade_node", "input", 0.0, 63.0),
    ("keyframe", "tolerance", 0.0, 1e6),
    ("grade_node", "pos", -1e6, 1e6),
    ("edit", "dtrack", -1000.0, 1000.0),
    ("timeline", "video_tracks", 0.0, 100.0),
    ("timeline", "audio_tracks", 0.0, 100.0),
    ("compound", "angle", 0.0, 1000.0),
    // seconds and speeds
    ("compound", "offsets", -3.6e6, 3.6e6),
    ("subtitle", "offset", -3.6e6, 3.6e6),
    ("subtitle", "fastest", 100.0, 200.0),
    ("subtitle", "duck", 0.0, 40.0),
    ("job", "timeout", 0.0, 3600.0),
    ("speed", "speed", pn_model::limits::SPEED[0], pn_model::limits::SPEED[1]),
    ("ui_control", "speed", -64.0, 64.0),
    ("mask", "expand", -4000.0, 4000.0),
    ("ui_control", "frames", -1e6, 1e6),
    // sizes
    ("*", "size", pn_model::limits::SIDE[0] as f64, pn_model::limits::SIDE[1] as f64),
    ("lut", "size", 5.0, 65.0),
    ("mask", "size", 128.0, 3840.0),
    ("mask", "radius", 0.0005, 1.0),
    ("grade", "range", 0.02, 2.0),
    ("mask", "soft", 0.0, 1.0),
    ("mask", "flow", 0.01, 1.0),
    ("mask", "pressure", 0.0, 1.0),
    ("motion_track", "fov", 1.0, 175.0),
    ("motion_track", "factor", 0.05, 20.0),
    ("motion_track", "angle", -3600.0, 3600.0),
    ("motion_track", "center", -8.0, 8.0),
    ("media_transcode", "height", 180.0, 2160.0),
    ("media_transcode", "deblur", 5.0, 100.0),
    ("fx", "radius", 0.001, 0.25),
    ("media_proxy", "height", 180.0, 2160.0),
    ("*", "width", 64.0, 4096.0),
    ("frame_get", "count", 1.0, 24.0),
    ("frame_get", "radius", 0.0, 64.0),
    ("frame_get", "cols", 1.0, 12.0),
    ("frame_save", "cols", 1.0, 12.0),
    ("frame_sheet", "offset", 0.0, 1e6),
    ("frame_sheet", "cols", 1.0, 12.0),
    ("frame_save", "offset", 0.0, 1e6),
    ("grade", "xy", 0.0, 1.0),
    ("openfx", "xy", -1e6, 1e6),
    ("openfx", "pixel", 0.001, 1000.0),
    ("grade", "patch", 0.0, 1.0),
    ("frame_save", "count", 1.0, 240.0),
    // sound
    ("audio_measure", "threshold", -120.0, 0.0),
    ("audio_measure", "width", 64.0, 1568.0),
    ("audio_measure", "height", 48.0, 784.0),
    ("audio_measure", "rate", 16000.0, 48000.0),
    ("audio_measure", "size", 1024.0, 65536.0),
    ("audio_measure", "min_silence", 0.0, 3600.0),
    ("audio_process", "level", -70.0, 0.0),
    ("audio_process", "max_true_peak", -70.0, 0.0),
    // colour
    ("*", "exposure", pn_model::limits::EXPOSURE[0] as f64, pn_model::limits::EXPOSURE[1] as f64),
    ("*", "mix", 0.0, 1.0),
    ("*", "lut_mix", 0.0, 1.0),
    ("*", "look_mix", 0.0, 1.0),
    ("grade", "strength", 0.0, 1.0),
    ("grade", "memory", 1.0, 9.0),
    ("grade", "slope", 0.0, 1000.0),
    ("grade", "offset", -1000.0, 1000.0),
    ("grade", "power", 0.001, 1000.0),
    ("grade", "sat", 0.0, 1000.0),
    // pictures
    ("media_analyze", "sensitivity", 0.0, 1.0),
    ("media_analyze", "step", 1.0, 1e4),
    ("media_analyze", "count", 1.0, 500.0),
    ("media_analyze", "window", 0.5, 600.0),
    ("media_analyze", "margin", 0.0, 0.45),
    ("media_analyze", "max_zoom", 1.0, 10.0),
    ("media_analyze", "channel", 1.0, 256.0),
    ("motion_track", "every", 1.0, 1e5),
    ("stabilize", "smooth", pn_model::limits::STAB_SMOOTH[0] as f64, pn_model::limits::STAB_SMOOTH[1] as f64),
    ("stabilize", "max_zoom", 1.0, 10.0),
    ("stabilize", "strength", 0.0, 100.0),
    ("stabilize", "zoom", 0.0, 10.0),
    ("stabilize", "focal", 0.0, 2000.0),
    ("stabilize", "margin", 0.0, 0.45),
    ("immersive", "yaw", -3600.0, 3600.0),
    ("immersive", "pitch", -90.0, 90.0),
    ("immersive", "roll", -3600.0, 3600.0),
    ("immersive", "fov", 5.0, 170.0),
    ("immersive", "width", 64.0, 4096.0),
    ("immersive", "convergence", -10.0, 10.0),
    ("immersive", "up", -10.0, 10.0),
    ("immersive", "size", -10.0, 10.0),
    ("immersive", "offset", -1e7, 1e7),
    ("immersive", "window_left", 0.0, 20.0),
    ("immersive", "window_right", 0.0, 20.0),
    ("photo", "base", 0.0, 1.0),
    ("photo", "rating", -1.0, 5.0),
    ("photo", "step", 0.0, 1e12),
    ("photo", "quality", 0.0, 1.0),
    ("photo", "alike", 0.0, 1.0),
    ("photo", "radius", 0.0005, 1.0),
    ("photo", "soft", 0.0, 1.0),
    ("photo", "flow", 0.01, 1.0),
    ("photo", "width", 0.0, 200.0),
    ("photo", "pick", 1.0, 100.0),
    ("photo", "pressure", 0.0, 1.0),
    ("photo", "amount", 0.0, 200.0),
    ("photo", "sensitivity", 0.0, 1.0),
    ("photo", "spot", 1.0, 1e9),
    ("photo", "source", -1.0, 2.0),
    ("photo", "tones", 0.0, 1.0),
    ("photo", "hue", -100.0, 100.0),
    ("photo", "saturation", -100.0, 100.0),
    ("photo", "luminance", -100.0, 100.0),
    ("photo", "range", 0.0, 100.0),
    ("photo", "xy", 0.0, 1.0),
    ("photo", "sharpness", 0.0, 100.0),
    ("photo", "watermark_size", 1.0, 100.0),
    ("photo", "watermark_opacity", 0.0, 100.0),
    ("photo", "size", 16.0, 16384.0),
    ("photo", "limit", 1.0, 100_000.0),
    ("photo", "margin", 0.0, 100.0),
    ("photo", "columns", 1.0, 20.0),
    ("photo", "rows", 1.0, 30.0),
    ("photo", "dpi", 72.0, 1200.0),
    ("photo", "gap", 0.0, 20.0),
    ("photo", "round", 0.0, 50.0),
    ("stabilize", "step", 1.0, 1e4),
    ("mask", "point", 0.0, 1.0),
    ("transition", "align", 0.0, 1.0),
    // keyframes: the parameter's own range is told with the value
    ("keyframe", "v", -3.4e38, 3.4e38),
    ("keyframe", "vec", -3.4e38, 3.4e38),
    ("keyframe", "ease", -10.0, 10.0),
    ("keyframe", "factor", 0.01, 100.0),
    // answers, pages, revisions
    ("*", "max_tokens", 20.0, 1e6),
    ("frame_get", "max_tokens", 60.0, 8000.0),
    ("*", "offset", 0.0, 1e6),
    ("conform", "limit", 1.0, 20_000.0),
    ("conform", "limit_unlike", 0.001, 1.0),
    ("render", "picture", 0.0, 1e8),
    ("vfx", "handles", 0.0, 1000.0),
    ("vfx", "start", 0.0, 1e7),
    ("vfx", "step", 1.0, 100_000.0),
    ("timeline_index", "limit", 1.0, 20_000.0),
    ("timeline_compare", "limit", 1.0, 10_000.0),
    ("match_frame", "limit", 1.0, 10_000.0),
    ("project_manager", "limit", 1.0, 10_000.0),
    ("project_manager", "frame", 0.0, 1e9),
    ("sound_library", "limit", 1.0, 1000.0),
    ("device", "min", -1e9, 1e9),
    ("device", "max", -1e9, 1e9),
    ("device", "step", -1e6, 1e6),
    ("device", "seconds", 0.2, 120.0),
    ("device", "channel", 1.0, 64.0),
    // a day at 60 frames a second, either way
    ("device", "offset", -5_184_000.0, 5_184_000.0),
    ("device", "freewheel", 0.0, 250.0),
    ("device", "height", 720.0, 1080.0),
    ("device", "area", 1.0, 100.0),
    ("device", "patch", 1.0, 10_000.0),
    ("device", "xyz", -0.5, 30_000.0),
    ("device", "yxy", 0.0, 30_000.0),
    ("device", "points", 17.0, 65.0),
    ("device", "nits", 0.1, 30_000.0),
    ("audio_record", "note", 0.0, 127.0),
    ("audio_record", "group", 0.0, 16.0),
    ("audio_record", "velocity", 1.0, 127.0),
    ("hook", "timeout", 1.0, 600.0),
    ("hook", "retries", 0.0, 5.0),
    ("script", "timeout", 1.0, 3600.0),
    ("script", "run", 1.0, 9e15),
    ("capture", "rate", 1.0, 240.0),
    ("capture", "back", 0.0, 600.0),
    ("capture", "before", 0.0, 60.0),
    ("capture", "after", 0.0, 60.0),
    ("capture", "speed", 5.0, 100.0),
    ("model", "seed", 0.0, 9e15),
    ("collab", "bytes", 0.0, 9e15),
    ("capture", "steps", -100.0, 100.0),
    ("capture", "track", 0.0, 1.0),
    ("capture", "advance", 0.0, 100.0),
    ("capture", "handles", 0.0, 250.0),
    ("capture", "preroll", 0.0, 30.0),
    ("media_text", "limit", 1.0, 100_000.0),
    ("media_usage", "limit", 1.0, 100_000.0),
    ("history", "before", 0.0, 9e15),
    ("recipe", "from", 0.0, 9e15),
    ("recipe", "until", 0.0, 9e15),
    ("qc", "since_rev", 0.0, 9e15),
    ("collab", "since", 0.0, 9e15),
    ("collab", "after", 0.0, 9e15),
    ("collab", "wait", 0.0, 25.0),
    ("collab", "lease", 0.0, 9e15),
    ("collab", "seconds", 1.0, 3600.0),
    ("cache", "timeout", 0.0, 3600.0),
    ("cache", "days", 0.0, 36_500.0),
    ("cache", "samples", 1.0, 10_000.0),
    // cutting
    ("trim", "rate", -64.0, 64.0),
    ("trim", "seconds", 0.0, 86_400.0),
    ("speed", "percent", -10_000.0, 10_000.0),
    ("speed", "strength", 0.05, 1.0),
    ("speed", "fps", 0.001, 1e6),
    ("playback", "speed", -32.0, 32.0),
    ("playback", "seconds", 3.0, 600.0),
    ("nudge", "steps", -1e6, 1e6),
    ("render_in_place", "handles", 0.0, 600.0),
    ("variables", "start", -1e9, 1e9),
    ("take", "take", 0.0, 1e5),
    ("*", "rating", -1.0, 5.0),
    ("multicam", "min", 1.0, 64.0),
    ("multicam", "shift", -3.6e6, 3.6e6),
    ("multicam", "gap", 0.001, 86_400.0),
    ("*", "max_offset", 0.1, 86_400.0),
    ("*", "offsets", -3.6e6, 3.6e6),
    ("media_analyze", "cuts", 0.0, 3.6e6),
    ("*", "distances", 0.0, 2000.0),
    ("*", "least", 0.0, 1.0),
    ("media_search", "least", -1.0, 1.0),
    ("media_search", "count", 1.0, 200.0),
    // media
    ("media_get", "at", 0.0, 1e9),
    ("media_get", "from", 0.0, 1e9),
    ("media_get", "to", 0.0, 1e9),
    ("media_text", "offset", -3.6e6, 3.6e6),
    ("*", "stream", 0.0, 1000.0),
    ("review", "height", 180.0, 2160.0),
    // speech and captions
    ("transcribe", "count", 1.0, 32.0),
    ("transcript", "handles", 0.0, 60.0),
    ("transcript", "longest", 0.1, 60.0),
    ("transcript", "keep", 0.0, 10.0),
    ("transcript", "speaker", 0.0, 1000.0),
    ("transcript", "into", 0.0, 1000.0),
    ("transcript", "alternates", 0.0, 32.0),
    ("subtitle", "within", 0.0, 10.0),
    ("title", "rows", 1.0, 1e5),
    ("title", "nth", 1.0, 1e5),
    ("title", "chars", 0.0, 1e6),
    ("title", "line", 1.0, 1e5),
    ("title", "word", 1.0, 1e5),
    ("title", "lines", 1.0, 1000.0),
    ("title", "width", 0.02, 2.0),
    ("title", "size", 1.0, 100.0),
    ("title", "opacity", 0.0, 100.0),
    ("title", "margin", 0.0, 40.0),
    ("title", "version", 1.0, 1e6),
    // sound
    ("audio_process", "threshold", -120.0, 0.0),
    ("audio_process", "min_silence", 0.05, 60.0),
    ("audio_process", "pad", 0.0, 10.0),
    ("audio_process", "clean", 0.0, 100.0),
    ("audio_process", "way", 0.0, 100.0),
    ("audio_process", "amount", 0.0, 100.0),
    ("audio_process", "speed", 50.0, 200.0),
    ("audio_process", "pitch", -12.0, 12.0),
    // (a record of consent, by its id: ids of a project begin at 1)
    ("audio_process", "id", 1.0, 9e15),
    ("audio_process", "within", 0.0005, 0.1),
    ("audio_process", "samples", -8.0, 8.0),
    ("audio_process", "music", -70.0, 70.0),
    ("audio_bus", "level", -1000.0, 1000.0),
    ("audio_bus", "pan", -100.0, 100.0),
    ("audio_monitor", "dim", -100.0, 0.0),
    ("audio_monitor", "level", -100.0, 12.0),
    ("audio_monitor", "reference", -100.0, 12.0),
    ("audio_monitor", "dbfs", -100.0, 0.0),
    ("audio_monitor", "hz", 10.0, 1e5),
    ("audio_monitor", "every", 0.2, 60.0),
    ("audio_monitor", "channels", 1.0, 512.0),
    ("audio_monitor", "trim", -60.0, 12.0),
    ("audio_monitor", "delay", 0.0, 100.0),
    ("audio_monitor", "head", -180.0, 180.0),
    ("audio_automation", "v0", -3.4e38, 3.4e38),
    ("audio_automation", "v1", -3.4e38, 3.4e38),
    ("audio_automation", "period", 0.02, 1e6),
    ("audio_automation", "width", 0.0, 100.0),
    ("audio_record", "preroll", 0.0, 60.0),
    ("audio_record", "inputs", 0.0, 8.0),
    ("audio_record", "passes", 0.0, 1000.0),
    ("audio_record", "count", 0.0, 64.0),
    ("audio_record", "beat", 0.05, 10.0),
    ("audio_units", "number", -1e6, 1e6),
    ("sound_library", "shorter", 0.0, 1e6),
    ("sound_library", "longer", 0.0, 1e6),
    ("sound_library", "channels", 1.0, 64.0),
    ("sound_library", "from", 0.0, 86_400.0),
    ("sound_library", "volume", -1000.0, 1000.0),
    ("sound_library", "secs", 6.0, 1200.0),
    ("sound_library", "bpm", 40.0, 200.0),
    ("sound_library", "seed", 0.0, 1e9),
    // pictures
    ("frame_get", "max_bytes", 50_000.0, 5e7),
    ("frame_get", "fps", 0.02, 60.0),
    ("light_report", "step", 1.0, 1_048_576.0),
    ("still_export", "quality", 0.05, 1.0),
    ("crop", "soft", 0.0, 1000.0),
    ("crop", "x", 0.0, 1.0),
    ("crop", "y", 0.0, 1.0),
    ("pan_zoom", "amount", 1.01, 4.0),
    ("pan_zoom", "longest", 2.0, 600.0),
    ("pan_zoom", "strength", 0.0, 1.0),
    ("photo", "at", -180.0, 180.0),
    ("photo", "minutes", 0.0, 1440.0),
    ("photo", "offset", -14.0, 14.0),
    ("motion_track", "offset", -1e5, 1e5),
    ("stabilize", "point", 0.0, 1.0),
    ("mask", "opacity", 0.0, 1.0),
    ("mask", "feather", 0.0, 10_000.0),
    ("comp", "opacity", 0.0, 1.0),
    ("comp", "feather", 0.0, 10_000.0),
    ("comp", "pos", -1e6, 1e6),
    ("privacy", "strength", 0.0, 100.0),
    ("privacy", "margin", 0.0, 3.0),
    ("privacy", "step", 1.0, 60.0),
    // films that are made
    ("assemble", "secs", 1.0, 36_000.0),
    ("assemble", "speed", 50.0, 200.0),
    ("assemble", "seed", 0.0, 9e15),
    ("assemble", "pace", 0.05, 20.0),
    ("assemble", "shortest", 0.04, 3600.0),
    ("assemble", "longest", 0.04, 3600.0),
    ("assemble", "from", 0.0, 86_400.0),
    ("assemble", "nat", -100.0, 24.0),
    ("assemble", "dissolve", 0.0, 10.0),
    ("assemble", "cut", 1.0, 1e5),
    ("variant", "secs", 0.0, 36_000.0),
    ("variant", "count", 1.0, 20.0),
    ("mask", "edge", 0.0, 200.0),
    ("variant", "shortest", 3.0, 600.0),
    ("variant", "longest", 3.0, 600.0),
    ("cover", "count", 1.0, 24.0),
];
/// How many numbers a list of them has.
const LENGTHS: &[(&str, &str, u64, u64)] = &[
    ("comp", "pressure", 1, 4096),
    ("mask", "pressure", 1, 4096),
    ("photo", "pressure", 1, 4096),
    ("comp", "at_xy", 2, 2),
    ("device", "xyz", 3, 3),
    ("device", "yxy", 3, 3),
    // (a floating window: top and bottom)
    ("immersive", "window_left", 2, 2),
    ("immersive", "window_right", 2, 2),
    ("comp", "range", 2, 2),
    ("comp", "rect", 4, 4),
    ("audio_process", "samples", 1, 4800), ("audio_record", "inputs", 1, 64), ("audio_monitor", "channels", 2, 2), ("audio_monitor", "trim", 2, 2), ("audio_monitor", "delay", 2, 2), ("audio_monitor", "head", 3, 3),
    ("grade", "xy", 2, 2),
    ("photo", "source", 2, 2),
    ("photo", "xy", 2, 2),
    ("photo", "at", 2, 2),
    ("photo", "base", 2, 2),
    ("photo", "tones", 2, 4),
    ("openfx", "xy", 2, 2),
    ("grade", "patch", 4, 4),
    ("scope_read", "region", 4, 4),
    ("*", "size", 2, 2),
    ("grade_node", "pos", 2, 2),
    ("grade", "slope", 3, 3),
    ("grade", "offset", 3, 3),
    ("grade", "power", 3, 3),
    ("mask", "point", 2, 2),
    ("keyframe", "ease", 4, 4),
    ("keyframe", "vec", 1, 4),
    ("*", "point", 2, 2),
    ("*", "feather", 2, 2),
    ("comp", "pos", 2, 2),
    ("motion_track", "offset", 2, 2),
    ("motion_track", "center", 2, 2),
    ("title", "chars", 2, 2),
    ("title", "rows", 1, 2000),
    ("media_sync", "offsets", 1, 1000),
    ("media_sync", "distances", 1, 1000),
    ("multicam", "offsets", 1, 1000),
    ("multicam", "distances", 1, 1000),
    ("compound", "offsets", 1, 1000),
    ("media_analyze", "cuts", 1, 5000),
];
fn of<'a, T>(l: &'a [(&'a str, &'a str, T, T)], tool: &str, arg: &str) -> Option<&'a (&'a str, &'a str, T, T)> {
    let on = |t: &str| l.iter().find(|x| x.0 == t && x.1 == arg);
    on(tool).or_else(|| on("*"))
}
/// The range of a number that a tool takes: a field of the window has the same.
pub fn range(tool: &str, arg: &str) -> Option<(f64, f64)> {
    of(RANGES, tool, arg).map(|x| (x.2, x.3))
}
/// Writes the ranges into the schema of a tool.
pub fn bound(tool: &str, schema: &mut Value) {
    for (k, p) in schema["properties"].as_object_mut().into_iter().flatten() {
        let list = p["type"] == "array";
        let n = if list { &mut p["items"] } else { &mut *p };
        if !matches!(n["type"].as_str(), Some("number" | "integer")) {
            continue;
        }
        if let Some((_, _, lo, hi)) = of(RANGES, tool, k) {
            let whole = n["type"] == "integer";
            let num = |x: f64| if whole || x.fract() == 0.0 && x.abs() < 1e15 { json!(x as i64) } else { json!(x) };
            (n["minimum"], n["maximum"]) = (num(*lo), num(*hi));
        }
        if let Some((_, _, lo, hi)) = of(LENGTHS, tool, k).filter(|_| list) {
            (p["minItems"], p["maxItems"]) = (json!(lo), json!(hi));
        }
    }
}
/// The ranges again taken out: the list of tools is short, what is outside is refused with the range.
pub fn unbound(schema: &mut Value) {
    match schema {
        Value::Object(m) => {
            for k in ["minimum", "maximum", "minItems", "maxItems"] {
                if m.get(k).is_some_and(Value::is_number) {
                    m.shift_remove(k);
                }
            }
            m.values_mut().for_each(unbound)
        }
        Value::Array(l) => l.iter_mut().for_each(unbound),
        _ => {}
    }
}
/// Problems found; `v` holds the converted arguments.
pub fn coerce(schema: &Value, v: &mut Value) -> Vec<String> {
    let mut out = vec![];
    value(schema, v, "", &mut out);
    out.truncate(8);
    out
}
/// Free objects whose members are known before the command looks at them: (tool, argument, members). Members that depend on something else (parameters of a
/// kind, rules of a language) are checked by the command; tests/members.rs has a case for each of them.
pub const MEMBERS: &[(&str, &str, Members)] = &[
    ("photo", "within", || numbers(&["long", "short", "width", "height", "percent", "megapixels"])),
    ("assemble", "limits", || numbers(&["light", "colour", "tilt", "shake", "shortest", "longest", "eye", "alike", "good"])),
    ("assemble", "lines", || json!({"media": id(), "start": number(), "end": number(), "text": text(), "speaker": text()})),
    ("assemble", "swap", || json!({"cut": count(), "to": count()})),
    ("variant", "parts", || json!({"from": time(), "to": time(), "name": text()})),
    ("qc", "limits", || numbers(&["clip", "crush", "cast", "gamut", "black", "light", "colour", "black_s", "flash", "still", "frozen_s", "short", "silence_db", "silence_s", "phase", "phase_s", "levels", "duplicate_s"])),
    ("media_table", "cells", || json!({"id": id(), "column": text(), "value": {}})),
    ("multicam", "angles", || json!({"name": text(), "media": {"type": ["string", "integer", "array"], "items": id()}})),
    ("multicam", "cuts", || json!({"at": time(), "angle": id()})),
    ("multicam", "rules", || {
        let mut p = numbers(&["min_shot", "max_shot", "reaction", "lead", "opening"]);
        p["lips"] = json!({"type": "boolean"});
        p["wide"] = json!({"type": ["string", "integer", "array"], "items": id()});
        p
    }),
    ("speed", "segments", || json!({"part": number(), "percent": number()})),
    ("speed", "keys", || json!({"t": number(), "percent": number()})),
    ("trim", "edits", || json!({"clip": id(), "edge": {"type": "string", "enum": ["head", "tail"]}})),
    ("select", "edits", || json!({"clip": id(), "edge": {"type": "string", "enum": ["head", "tail"]}})),
    ("transcript", "items", || json!({"text": text(), "start": time(), "end": time()})),
    ("transcript", "spans", || json!({"id": id(), "words": {"type": "array"}, "from": time(), "to": time(), "stream": count()})),
    ("macro", "params", || json!({"name": text(), "default": {}, "about": text()})),
    ("capture", "list", || json!({"name": text(), "in": text(), "out": text(), "reel": text()})),
    ("macro", "steps", || json!({"tool": text(), "args": {"type": "object"}})),
    ("keyframe", "handles", || json!({"out": {}, "in": {}})),
    ("color_manage", "def", || {
        let or_array = json!({"type": ["string", "array"]});
        json!({"id": text(), "name": text(), "primaries": or_array, "white": or_array, "curve": {"type": ["string", "object"]}, "luts": {"type": "object"}, "kind": text(), "clip": number(), "file": text(), "pounce_color_space": number()})
    }),
    ("motion_track", "export", || json!({"position": text(), "x": text(), "y": text(), "rotation": text(), "scale": text()})),
    ("review", "shapes", || json!({"kind": text(), "points": {"type": "array"}, "color": text(), "width": number()})),
    ("marker", "shapes", || json!({"kind": text(), "points": {"type": "array"}, "color": text(), "width": number()})),
];
type Members = fn() -> Value;
fn text() -> Value {
    json!({"type": "string"})
}
fn number() -> Value {
    json!({"type": "number"})
}
fn count() -> Value {
    json!({"type": "integer", "minimum": 0})
}
fn id() -> Value {
    json!({"type": ["string", "integer"]})
}
fn time() -> Value {
    json!({"type": ["string", "number"]})
}
fn numbers(names: &[&str]) -> Value {
    names.iter().map(|n| (n.to_string(), json!({"type": "number", "minimum": 0}))).collect::<Map<_, _>>().into()
}
/// What is wrong with the members of free objects in a call.
pub(crate) fn inside(tool: &str, v: &mut Value) -> Vec<String> {
    let mut bad = vec![];
    for (_, arg, props) in MEMBERS.iter().filter(|m| m.0 == tool) {
        let mut one = |at: String, x: &mut Value| match members(&at, props(), x) {
            Ok(y) => *x = y,
            Err(e) => bad.push(format!("{e:#}")),
        };
        match v.get_mut(*arg) {
            Some(Value::Array(l)) => l.iter_mut().enumerate().filter(|(_, x)| x.is_object()).for_each(|(i, x)| one(format!("{arg}[{i}]"), x)),
            Some(x) if x.is_object() => one(arg.to_string(), x),
            _ => {}
        }
    }
    bad
}
/// An object that stands inside of an argument, with the members it can have: the same rules as for arguments. `at`: what it is called.
pub fn members(at: &str, props: Value, v: &Value) -> pn_base::Result<Value> {
    let mut v = v.clone();
    let bad = coerce(&json!({"type": "object", "properties": props, "additionalProperties": false}), &mut v);
    pn_base::ensure!(v.is_object() && bad.is_empty(), "{at}: {}", if bad.is_empty() { "expected an object".into() } else { bad.join("; ") });
    Ok(v)
}
fn value(sc: &Value, v: &mut Value, path: &str, out: &mut Vec<String>) {
    let types: Vec<&str> = match &sc["type"] {
        Value::String(t) => vec![t],
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    if !types.is_empty() && !types.iter().any(|t| is(t, v)) {
        match types.iter().find_map(|t| convert(t, sc, v)) {
            Some(c) => *v = c,
            None => return out.push(format!("{path}: expected {}, got {}", expected(sc), brief(v))),
        }
    }
    if let Some(c) = v.as_f64().filter(|f| types == ["integer"] && !v.is_i64() && !v.is_u64() && f.fract() == 0.0) {
        *v = json!(c as i64)
    }
    if let Some(opts) = sc["enum"].as_array().filter(|o| !o.contains(v)) {
        let word = v.as_str().unwrap_or("");
        let same: Vec<&Value> = opts.iter().filter(|o| o.as_str().is_some_and(|o| !word.is_empty() && squash(o) == squash(word))).collect();
        match same[..] {
            [c] => *v = c.clone(),
            _ => out.push(format!("{path}='{}' is not valid. Use one of: {}", v.as_str().map_or(brief(v), str::to_string), opts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))),
        }
    }
    if let Some(x) = v.as_f64() {
        let (lo, hi) = (sc["minimum"].as_f64(), sc["maximum"].as_f64());
        if lo.is_some_and(|m| x < m) || hi.is_some_and(|m| x > m) {
            out.push(format!("{path}: expected {}, got {}", expected(sc), brief(v)))
        }
    }
    match v {
        Value::Object(m) => object(sc, m, path, out),
        Value::Array(a) => {
            let (n, lo, hi) = (a.len() as u64, sc["minItems"].as_u64(), sc["maxItems"].as_u64());
            if lo.is_some_and(|m| n < m) || hi.is_some_and(|m| n > m) {
                return out.push(format!("{path}: expected {}, got {n}", expected(sc)));
            }
            let items = &sc["items"];
            for (i, x) in a.iter_mut().enumerate().filter(|_| items.is_object()) {
                value(items, x, &format!("{path}[{i}]"), out)
            }
        }
        _ => {}
    }
}
/// What a client that still says `held` of a job is told (it is `enabled` since, the other way round; `held` is what a job waits for).
pub const HELD: &str = "held is now enabled (held=true is enabled=false)";
fn object(sc: &Value, m: &mut Map<String, Value>, path: &str, out: &mut Vec<String>) {
    let none = Map::new();
    let props = sc["properties"].as_object().unwrap_or(&none);
    let at = |k: &str| if path.is_empty() { k.to_string() } else { format!("{path}.{k}") };
    // null is an absent option
    m.retain(|k, v| !(v.is_null() && props.contains_key(k)));
    for (k, v) in m.iter_mut() {
        match props.get(k) {
            Some(p) => value(p, v, &at(k), out),
            // (a word of before that means the other way round: said, not guessed)
            None if k == "held" && props.contains_key("enabled") => out.push(format!("unknown argument '{}': {HELD}", at(k))),
            None if sc["additionalProperties"] == false => out.push(format!(
                "unknown argument '{}'.{} Valid: {}",
                at(k),
                crate::meant_by(k, props.keys().map(String::as_str)).map_or(String::new(), |n| format!(" Did you mean {n}?")),
                props.keys().cloned().collect::<Vec<_>>().join(", ")
            )),
            None => {}
        }
    }
    for k in sc["required"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|k| !m.contains_key(*k)) {
        let one_of = props.get(k).and_then(|p| p["enum"].as_array()).map(|e| format!(": one of {}", e.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")));
        out.push(format!("missing required argument '{}'{}", at(k), one_of.unwrap_or_default()))
    }
}
fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
fn is(t: &str, v: &Value) -> bool {
    match t {
        "string" => v.is_string(),
        "integer" => v.as_f64().is_some_and(|f| f.fract() == 0.0 && f.abs() < 1e18),
        "number" => v.is_number(),
        "boolean" => v.is_boolean(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        "null" => v.is_null(),
        _ => true,
    }
}
/// What a value of the wrong type unambiguously means.
fn convert(t: &str, sc: &Value, v: &Value) -> Option<Value> {
    let text = v.as_str().map(str::trim);
    let parsed = || serde_json::from_str::<Value>(text?).ok();
    match t {
        "number" | "integer" => {
            let n = text?.parse::<i64>().map(Value::from).ok().or_else(|| text?.parse::<f64>().ok().filter(|f| f.is_finite()).map(Value::from))?;
            is(t, &n).then_some(n)
        }
        "boolean" => match text?.to_ascii_lowercase().as_str() {
            "true" => Some(true.into()),
            "false" => Some(false.into()),
            _ => None,
        },
        "string" => v.is_number().then(|| v.to_string().into()),
        "object" => parsed().filter(Value::is_object),
        "array" => parsed().filter(Value::is_array).or_else(|| {
            let mut one = v.clone();
            let mut bad = vec![];
            if v.is_null() || !sc["items"].is_object() {
                return None;
            }
            value(&sc["items"], &mut one, "", &mut bad);
            bad.is_empty().then(|| json!([one]))
        }),
        _ => None,
    }
}
fn expected(sc: &Value) -> String {
    let span = match (sc["minimum"].as_f64(), sc["maximum"].as_f64()) {
        (Some(a), Some(b)) => format!(" from {a} to {b}"),
        (Some(a), None) => format!(" of at least {a}"),
        (None, Some(b)) => format!(" of at most {b}"),
        _ => String::new(),
    };
    match &sc["type"] {
        Value::String(t) if t == "boolean" => "true or false".into(),
        Value::String(t) if t == "array" => {
            let n = match (sc["minItems"].as_u64(), sc["maxItems"].as_u64()) {
                (Some(a), Some(b)) if a == b => format!(" {a}"),
                (Some(a), Some(b)) => format!(" {a} to {b}"),
                _ => String::new(),
            };
            format!("a list of{n} {}s", sc["items"]["type"].as_str().unwrap_or("value"))
        }
        Value::String(t) => format!("{t}{span}"),
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" or "),
        _ => "a value".into(),
    }
}
fn brief(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() <= 60 { s } else { format!("{}…", s.chars().take(60).collect::<String>()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The same arguments mean the same through MCP and directly.
    #[test]
    fn same_rules_as_mcp() {
        let samples = [
            json!(null), json!(true), json!(false), json!(0), json!(5), json!(-3), json!(1.5), json!(2.0), json!(1e20), json!("x"), json!(""), json!("true"), json!("True"), json!("yes"), json!("5"), json!("1.5"),
            json!("nan"), json!("[1,2]"), json!("{\"a\":1}"), json!([]), json!([1]), json!(["a", 2]), json!({}), json!({"a": 1}), json!([{"tool": "x"}]),
        ];
        let mut n = 0;
        for t in crate::tools::all() {
            let sc = t.input_schema();
            for (k, p) in sc["properties"].as_object().unwrap() {
                let mut s = samples.to_vec();
                s.extend(p["enum"].as_array().into_iter().flatten().take(3).flat_map(|e| [e.clone(), json!(e.as_str().unwrap_or("").to_uppercase())]));
                for x in s {
                    let one = json!({"type": "object", "properties": {k.as_str(): p}, "additionalProperties": false});
                    let (mut a, mut b) = (json!({k.as_str(): x}), json!({k.as_str(): x}));
                    let (pa, pb) = (coerce(&one, &mut a), pn_mcp::schema::coerce(&one, &mut b));
                    assert_eq!(pa.is_empty(), pb.is_empty(), "{}.{k} = {x}: here {pa:?}, MCP {pb:?}", t.name);
                    if pa.is_empty() {
                        assert_eq!(a, b, "{}.{k} = {x}", t.name)
                    }
                    n += 1
                }
            }
        }
        assert!(n > 5000);
    }
    /// X7: no argument takes a value that is not one of its own: type, range, length and words. What is taken means what was given.
    #[test]
    fn no_argument_takes_another_value() {
        let mut n = 0;
        for t in crate::tools::all() {
            let sc = t.input_schema();
            for (k, p) in sc["properties"].as_object().unwrap() {
                let one = json!({"type": "object", "properties": {k.as_str(): p}, "additionalProperties": false});
                let mut ask = |v: Value| {
                    n += 1;
                    let mut a = json!({k.as_str(): v});
                    coerce(&one, &mut a).is_empty().then(|| a[k.as_str()].clone())
                };
                let at = format!("{}.{k}", t.name);
                let Some(ty) = p["type"].as_str() else { continue };
                let list = ty == "array";
                let item = if list { &p["items"] } else { p };
                let len = p["minItems"].as_u64().unwrap_or(1) as usize;
                let wrap = |v: Value| if list { Value::Array(vec![v; len]) } else { v };
                match item["type"].as_str().unwrap_or("") {
                    w @ ("number" | "integer") => {
                        let (lo, hi) = (item["minimum"].as_f64(), item["maximum"].as_f64());
                        let (Some(lo), Some(hi)) = (lo, hi) else { panic!("{at} has no range: put it into RANGES") };
                        assert!(lo < hi, "{at}");
                        let step = if w == "integer" { 1.0 } else { (hi - lo) * 1e-3 };
                        for bad in [json!(lo - step), json!(hi + step), json!(true), json!("abc"), json!([[1]]), json!({})] {
                            assert_eq!(ask(wrap(bad.clone())), None, "{at} = {bad}");
                        }
                        for good in [lo, hi] {
                            let got = ask(wrap(json!(good))).unwrap_or_else(|| panic!("{at} = {good} is refused"));
                            let got = if list { got[0].as_f64() } else { got.as_f64() };
                            assert_eq!(got, Some(good), "{at}");
                        }
                        assert!(w == "number" || ask(wrap(json!(lo + 0.5))).is_none(), "{at} takes fractions");
                        if list {
                            assert!(p["maxItems"].as_u64().is_some_and(|m| ask(Value::Array(vec![json!(lo.max(0.0)); m as usize + 1])).is_none()), "{at}: any number of numbers");
                        }
                    }
                    "boolean" => {
                        for bad in [json!(1), json!(0), json!("yes"), json!("1"), json!([true, false]), json!({})] {
                            assert_eq!(ask(wrap(bad.clone())), None, "{at} = {bad}");
                        }
                    }
                    "string" => {
                        for bad in [json!(true), json!({}), json!([[1]])] {
                            assert_eq!(ask(wrap(bad.clone())), None, "{at} = {bad}");
                        }
                        if item["enum"].is_array() {
                            assert_eq!(ask(wrap(json!("no such word"))), None, "{at}");
                        }
                    }
                    _ => {}
                }
            }
        }
        assert!(n > 2000, "{n}");
    }
    /// What an argument says is used as it is: nothing is brought into a range behind the caller's back where it is read. Places in lists go
    /// through `value::place`, which says so.
    #[test]
    fn arguments_are_not_clamped_where_they_are_read() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (mut dirs, mut bad) = (vec![root.clone()], vec![]);
        while let Some(f) = dirs.pop() {
            if f.is_dir() {
                dirs.extend(std::fs::read_dir(&f).unwrap().flatten().map(|e| e.path()));
                continue;
            }
            let s = std::fs::read_to_string(&f).unwrap();
            for (i, l) in s.split("#[cfg(test)]").next().unwrap().lines().enumerate() {
                let read = ["a.f64(", "a.i64(", "a.u32(", "a.u64("].iter().find_map(|r| l.split_once(r)).map(|x| x.1);
                let bends = |r: &str| [".clamp(", ".max(", ".min(", "as_f64().unwrap_or(", "as_i64().unwrap_or("].iter().any(|c| r.contains(c));
                // a default that is worked out may be bounded
                if read.filter(|r| !r.contains("_or_else(")).is_some_and(bends) || l.contains("a.list(") && l.contains("unwrap_or(0") {
                    bad.push(format!("{}:{}: {}", f.strip_prefix(&root).unwrap().display(), i + 1, l.trim()))
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
