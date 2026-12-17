//! Files that commands touch. One table says what every path argument is for, and one rule decides about every file that is written
//! (`pn_model::guard`): never onto recordings and other sources, the project, or what Pounce keeps; what exists is replaced only when the call
//! says so, whole or not at all; the name fits the content. `App::call` asks before a command runs, `put` again when it writes.
use crate::*;
use pn_model::guard;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// What a path argument is for.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Role {
    /// Only read.
    Read,
    /// Remembered by the project, the library or this Mac; the file stays as it is.
    Refer,
    /// A folder that gets new files; nothing in it is replaced.
    Into,
    /// A file of Pounce's own library: nothing outside of it can be named.
    Own,
    /// A project file that gets another name or place where nothing is; its content stays. Not one that somebody has open.
    Moved,
    /// A file that is written, and the endings it may have.
    Write(&'static [&'static str]),
    /// The same, named by the queue: it has rules of its own for names that are taken (keep_both, image sequences, two jobs).
    Render,
}
use Role::*;
pub struct PathArg {
    pub tool: &'static str,
    /// Operations in which the argument means this; none = all.
    pub ops: &'static [&'static str],
    pub arg: &'static str,
    pub role: Role,
}
const fn p(tool: &'static str, ops: &'static [&'static str], arg: &'static str, role: Role) -> PathArg {
    PathArg { tool, ops, arg, role }
}
pub(crate) const PICTURES: &[&str] = &["png", "jpg", "jpeg", "tif", "tiff", "exr", "dpx", "heic", "pdf"];
pub(crate) const PROJECT: &[&str] = &["pounce"];
pub(crate) const JSON: &[&str] = &["json"];
pub(crate) const JSONL: &[&str] = &["jsonl"];
pub(crate) const HTML: &[&str] = &["html"];
pub(crate) const CSV: &[&str] = &["csv"];
pub(crate) const EDL: &[&str] = &["edl"];
pub(crate) const MACRO: &[&str] = &["pouncemacro"];
pub(crate) const BIN: &[&str] = &["pouncebin"];
pub(crate) const TEMPLATE: &[&str] = &["pouncetemplate"];
pub(crate) const OWN_PRESET: &[&str] = &["pouncepresets"];
pub(crate) const PACKAGE: &[&str] = &[pn_engine::carry::package::EXTENSION];
pub(crate) const SETTINGS: &[&str] = &[crate::tools::settings_files::EXT];
pub(crate) const PRESET: &[&str] = &[pn_engine::render_presets::EXT];
/// What a list is written as (`pn_interchange::report::Kind`).
pub(crate) const LISTS: &[&str] = &["csv", "tsv", "json", "html", "pdf", "ale"];
/// Subtitles that are written (`pn_interchange::subtitle`).
pub(crate) const CAPTIONS: &[&str] = &["srt", "vtt", "webvtt", "ttml", "dfxp", "itt", "imsc", "ebutt", "ebuttd", "ass", "ssa", "sbv", "lrc", "scc", "stl", "txt"];
/// What a transcript is written as.
pub(crate) const TRANSCRIPTS: &[&str] = &["txt", "csv", "srt"];
/// Every path argument of every command. A test fails when a command has one that is not here.
pub const PATHS: &[PathArg] = &[
    p("project", &["new", "save", "save_as", "save_copy", "merge"], "path", Write(PROJECT)),
    p("project", &["open", "recover", "restore", "versions"], "path", Read),
    p("project", &["open"], "version", Read),
    p("project", &["merge"], "base", Read),
    p("project", &["merge"], "a", Read),
    p("project", &["merge"], "b", Read),
    p("project", &["activate", "close"], "id", Refer),
    p("project", &["archive"], "path", Into),
    p("project", &["recent_remove"], "path", Refer),
    p("diagnostics", &["save"], "path", Write(&["json"])),
    p("audio_process", &["field_mix"], "path", Write(&["caf", "wav"])),
    p("audio_bus", &["objects"], "path", Write(&["wav"])),
    p("diff", &["compare"], "a", Read),
    p("diff", &["compare"], "b", Read),
    p("project_settings", &[], "values.lut_dirs", Refer),
    p("media_import", &[], "paths", Read),
    p("media_import", &[], "watch", Read),
    p("media_set", &[], "lut", Refer),
    p("media_set", &[], "look", Refer),
    p("media_set", &[], "values.proxy_path", Refer),
    p("media_relink", &[], "folders", Read),
    p("media_relink", &[], "path", Refer),
    p("media_relink", &["along"], "paths", Read),
    p("media_browse", &[], "path", Read),
    p("media_ingest", &[], "paths", Read),
    p("media_ingest", &[], "to", Into),
    p("media_ingest", &[], "also", Into),
    p("media_ingest", &[], "report", Write(LISTS)),
    p("media_release", &[], "volume", Read),
    p("media_proxy", &[], "path", Refer),
    p("media_proxy", &["relink", "watch"], "folder", Read),
    p("media_transcode", &[], "to", Into),
    // pictures go into a folder of their own in it ("Pounce Pictures"): only files named by their content are written, replaced and removed there
    p("cache", &["set"], "folder", Into),
    p("render_in_place", &["start"], "to", Into),
    p("mask", &[], "files", Own),
    p("color_manage", &[], "lut", Refer),
    p("color_manage", &["ocio"], "config", Refer),
    p("color_manage", &["register"], "def.file", Read),
    p("color_manage", &["register"], "def.luts.to_linear", Read),
    p("color_manage", &["register"], "def.luts.from_linear", Read),
    p("color_manage", &[], "look", Refer),
    p("color_manage", &[], "values.monitor_lut.viewer", Refer),
    p("color_manage", &[], "values.monitor_lut.feed", Refer),
    p("color_manage", &[], "values.monitor_lut.scopes", Refer),
    p("color_manage", &[], "values.monitor_lut.output", Refer),
    p("color_manage", &["hdr10plus", "hdrvivid", "dolby"], "path", Read),
    p("color_manage", &["hdr10plus"], "to", Write(JSON)),
    p("color_manage", &["hdrvivid", "dolby"], "to", Write(&["xml"])),
    p("lut", &[], "lut", Refer),
    p("lut", &["import"], "paths", Read),
    p("lut", &["remove", "restore"], "paths", Own),
    p("lut", &["relink"], "path", Refer),
    p("lut", &["export", "convert"], "path", Write(&["cube", "clf"])),
    p("grade", &[], "lut", Refer),
    p("grade", &[], "look", Refer),
    p("grade", &["cdl_export"], "path", Write(&["cdl", "cc", "ccc"])),
    p("grade", &["amf_export"], "path", Write(&["amf"])),
    p("grade", &["cdl_import", "amf_import", "load"], "path", Read),
    p("grade", &["trace"], "from_seq", Read),
    p("grade", &["saved_remove"], "path", Own),
    p("grade_node", &[], "path", Read),
    p("grade_node", &[], "values.lut", Refer),
    p("keyframe", &["modifier"], "file", Read),
    p("subtitle", &["import_srt"], "path", Read),
    p("subtitle", &["export_srt"], "path", Write(&["srt"])),
    p("subtitle", &["export"], "path", Write(CAPTIONS)),
    p("transcript", &["import", "assemble"], "path", Read),
    p("transcript", &["align_script"], "script", Read),
    p("multicam", &["originals"], "paths", Read),
    p("transcript", &["export"], "path", Write(TRANSCRIPTS)),
    p("sound_library", &["index"], "paths", Read),
    p("sound_library", &["tag"], "paths", Own),
    p("sound_library", &["tag", "forget"], "path", Own),
    p("sound_library", &["search"], "folder", Own),
    p("sound_library", &["audition"], "path", Read),
    p("sound_library", &["add"], "path", Refer),
    p("frame_save", &[], "path", Write(PICTURES)),
    p("still_export", &["markers", "clips", "times"], "folder", Into),
    p("still_export", &["plan"], "folder", Refer),
    p("photo", &["export", "sidecar_write", "merge", "denoise", "enlarge", "tiles", "gallery", "document", "cutout"], "folder", Into),
    p("photo", &["incoming"], "folder", Read),
    p("photo", &["ingest"], "paths", Read),
    p("capture", &["tether"], "folder", Into),
    p("capture", &["batch"], "path", Read),
    p("photo", &["ingest"], "to", Into),
    p("photo", &["take_over"], "path", Read),
    p("photo", &["locate"], "track", Read),
    p("photo", &["take_over", "follow"], "folder", Read),
    p("photo", &["ingest"], "also", Into),
    p("photo", &["proof", "print"], "profile", Refer),
    p("photo", &["print"], "path", Write(&["pdf"])),
    p("photo", &["collage"], "path", Write(&["jpg", "jpeg", "png", "tif", "tiff"])),
    // (a text, or the path of a picture)
    p("photo", &["export"], "watermark", Refer),
    p("openfx", &["look"], "bundle", Read),
    p("model", &["install", "provider_add"], "path", Read),
    p("collab", &["cloud"], "copy", Read),
    p("model", &["write"], "path", Write(&["pouncenet"])),
    p("openfx", &["folders"], "folders", Refer),
    p("qc", &["scan", "flash", "verify"], "path", Read),
    p("frame_compare", &[], "a", Read),
    p("frame_compare", &[], "b", Read),
    p("render", &[], "path", Render),
    p("deliver", &["credentials", "upload", "kdm"], "path", Read),
    p("deliver", &["kdm"], "cert", Read),
    p("deliver", &["kdm"], "signer", Read),
    p("deliver", &["kdm"], "to", Write(&["xml"])),
    p("deliver", &["dispatch"], "folder", Into),
    p("deliver", &["nodes", "node_add", "recall", "retry"], "folder", Refer),
    p("render", &[], "values.location", Into),
    p("render", &[], "values.cover", Refer),
    p("render", &[], "values.watermark", Refer),
    p("render_preset", &["save", "update"], "values.location", Into),
    p("render_preset", &["export"], "path", Write(PRESET)),
    p("render_preset", &["export"], "folder", Into),
    p("render_preset", &["import"], "path", Read),
    p("prefs", &["export"], "path", Write(SETTINGS)),
    p("prefs", &["import"], "path", Read),
    p("prefs", &["keymap_export"], "path", Write(JSON)),
    p("prefs", &["keymap_import"], "path", Read),
    p("variant", &["render"], "folder", Into),
    p("light_report", &[], "path", Write(LISTS)),
    p("param_set", &[], "values.location", Into),
    p("param_set", &[], "values.cover", Refer),
    p("param_set", &[], "values.proxy", Refer),
    p("param_set", &[], "values.lut_dirs", Refer),
    p("param_set", &[], "values.viewer_lut", Refer),
    p("param_set", &[], "values.feed_lut", Refer),
    p("param_set", &[], "values.scopes_lut", Refer),
    p("param_set", &[], "values.output_lut", Refer),
    p("interchange", &["import"], "path", Read),
    p("interchange", &["import"], "search", Read),
    p("interchange", &["import"], "of", Refer),
    p("interchange", &["import"], "originals", Read),
    p("interchange", &["import"], "extract", Into),
    p("interchange", &["export"], "path", Write(&[])),
    p("conform", &["report"], "path", Write(LISTS)),
    p("vfx", &["pull"], "folder", Into),
    p("vfx", &["return"], "paths", Read),
    p("conform", &["edl"], "path", Write(EDL)),
    p("conform", &["compare"], "path", Read),
    p("conform", &["reconform"], "folder", Read),
    p("report", &["write"], "path", Write(LISTS)),
    p("media_table", &["export"], "path", Write(LISTS)),
    p("media_table", &["import"], "path", Read),
    p("review", &["export"], "path", Write(JSON)),
    p("review", &["publish"], "path", Write(HTML)),
    p("review", &["import", "collect"], "path", Read),
    p("review", &["publish", "sync"], "movie", Read),
    p("review", &["sync"], "folder", Into),
    p("project_package", &["write", "handoff"], "path", Write(PACKAGE)),
    p("project_package", &["archive"], "path", Into),
    p("project_package", &["contents", "verify", "restore", "merge", "return"], "path", Read),
    p("project_package", &["restore"], "to", Into),
    p("project_package", &["restore"], "search", Read),
    p("project_manager", &["info", "picture", "duplicate", "copy", "library_restore"], "path", Read),
    p("project_manager", &["rename", "move", "trash", "restore"], "path", Moved),
    p("project_manager", &["library_add"], "path", Refer),
    p("project_manager", &["move", "copy", "folder", "library_backup", "library_restore"], "to", Into),
    p("project_template", &["new", "export"], "path", Write(PROJECT)),
    p("project_template", &["preset_export"], "path", Write(JSON)),
    p("project_template", &["import", "preset_import"], "path", Read),
    p("project_check", &["report"], "path", Read),
    p("snapshot", &["branch"], "path", Write(PROJECT)),
    p("timeline_backup", &["restore"], "path", Own),
    p("media_manage", &["copy", "move", "transcode", "extract_audio", "clone", "ingest"], "to", Into),
    p("media_manage", &["clone", "ingest"], "paths", Read),
    p("media_manage", &["clone", "ingest"], "also", Into),
    p("media_manage", &["verify"], "path", Read),
    p("media_manage", &["clone", "ingest"], "report", Write(LISTS)),
    p("media_location", &["set"], "values", Refer),
    p("media_location", &["map", "unmap"], "from", Refer),
    p("media_location", &["map"], "to", Refer),
    p("media_search", &[], "like", Read),
    p("bin_file", &["export"], "path", Write(BIN)),
    p("bin_file", &["import", "contents"], "path", Read),
    p("immersive", &["author"], "path", Read),
    p("device", &["export"], "path", Write(JSON)),
    p("device", &["import"], "path", Read),
    p("device", &["calibrate"], "path", Write(LISTS)),
    p("device", &["calibrate"], "readings", Read),
    p("device", &["calibrate"], "folder", Into),
    // (a program of the person's; only they say which)
    p("chat", &["choose"], "path", Refer),
    p("hook", &["set"], "path", Refer),
    p("script", &["client"], "path", Write(&["py", "js"])),
    p("script", &["panel_install"], "path", Read),
    p("macro", &["export"], "path", Write(JSON)),
    p("macro", &["import"], "path", Read),
    p("fx", &["install", "add", "seal"], "path", Read),
    p("fx", &["seal", "new"], "to", Into),
    p("transition", &["set", "add"], "template", Read),
    p("recipe", &["export"], "path", Write(JSON)),
    p("recipe", &["import"], "path", Read),
    p("history", &["export_log"], "path", Write(JSONL)),
    p("help", &["write"], "path", Write(HTML)),
    p("comp", &["macro_save"], "path", Write(MACRO)),
    p("comp", &["template_save"], "path", Write(TEMPLATE)),
    p("comp", &["macro_add"], "path", Read),
    p("comp", &["import_3d"], "path", Refer),
    p("comp", &["export_camera"], "path", Write(crate::tools::comp_space::CAMERA)),
    p("comp", &["export_3d"], "path", Write(crate::tools::comp_space::SCENE)),
    p("comp", &["add", "import_3d"], "values.path", Refer),
    p("comp", &["set"], "values.lut", Refer),
    // (pictures between letters, also in what is nested: `mentioned` finds them by their name)
    p("title", &["add", "set"], "runs.image", Refer),
    p("title", &["add"], "template", Read),
    p("title", &["style"], "values.image", Refer),
    p("comp", &["set"], "values.runs.image", Refer),
    p("title", &["template_save"], "path", Write(TEMPLATE)),
    p("title", &["template_apply", "template_import", "from_csv", "data", "data_update"], "path", Read),
    p("library", &["export"], "path", Write(OWN_PRESET)),
    p("library", &["import"], "path", Read),
    p("library", &[], "folder", Own),
    p("place", &[], "source.media", Read),
    p("place", &[], "sources.media", Read),
];
/// The files a call is going to write, and what they may be called.
fn written(tool: &str, op: &str, args: &Value) -> Vec<(PathBuf, &'static [&'static str])> {
    let mine = PATHS.iter().filter(|x| x.tool == tool && (x.ops.is_empty() || x.ops.contains(&op)));
    mine.filter_map(|x| match x.role {
        Write(exts) => {
            let s = args[x.arg].as_str().filter(|s| !s.trim().is_empty())?;
            Some((ended(abs_path(s), exts), exts))
        }
        _ => None,
    })
    .collect()
}
/// Files that a call names as what is done with them.
pub(crate) fn by_role(tool: &str, op: &str, args: &Value, want: &dyn Fn(Role) -> bool) -> Vec<PathBuf> {
    let mine = PATHS.iter().filter(|x| x.tool == tool && (x.ops.is_empty() || x.ops.contains(&op)) && want(x.role));
    let file = |x: &PathArg, s: &str| match x.role {
        Write(exts) => ended(abs_path(s), exts),
        _ => abs_path(s),
    };
    mine.flat_map(|x| values(x, args).into_iter().filter(|s| !s.trim().is_empty() && !s.contains(':')).map(|s| file(x, s)).collect::<Vec<_>>()).collect()
}
/// What a path argument of a call holds: one, or several.
fn values<'a>(x: &PathArg, args: &'a Value) -> Vec<&'a str> {
    let v = x.arg.split('.').fold(args, |v, k| &v[k]);
    match v {
        Value::String(s) => vec![s.as_str()],
        Value::Array(l) => l.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    }
}
/// Files and folders that the arguments of a call name, whatever it does with them. (An argument may be a file or something else: "builtin:warm", "now".)
pub(crate) fn named(app: &App, tool: &str, args: &Value) -> Vec<PathBuf> {
    let op = args["op"].as_str().unwrap_or("");
    let mut out: Vec<PathBuf> = vec![];
    for x in PATHS.iter().filter(|x| x.tool == tool && (x.ops.is_empty() || x.ops.contains(&op))) {
        let sure = matches!(x.role, Write(_) | Into | Render | Moved);
        let is = |s: &&str| !s.trim().is_empty() && (sure || s.starts_with(['/', '~', '.']) || !s.contains(':') && (s.contains('/') || !file_ext(s).is_empty()));
        // (the state of another file: "timeline:3@/path/of/a.pounce")
        let of = values(x, args).into_iter().map(|s| s.split_once('@').map(|x| x.1).filter(|f| x.role == Read && f.starts_with(['/', '~', '.'])).unwrap_or(s));
        out.extend(of.filter(is).map(abs_path));
    }
    // what is saved without a name is saved where it is
    if let (true, Some(p)) = (matches!((tool, op), ("project", "save" | "autosave" | "seal")) && args["path"].is_null(), app.engine.doc.path()) {
        out.push(p)
    }
    out
}
/// Files that a call mentions anywhere in its arguments, also in what is nested in them: whatever stands where the model has a file (`fence::FILES`), and
/// whatever looks like a path where nobody writes words. Nothing has to be listed for that when an argument or a parameter is added. (What is wrapped in
/// another call is looked at when it runs.)
pub(crate) fn mentioned(tool: &str, args: &Value) -> Vec<String> {
    fn walk(key: &str, v: &Value, out: &mut Vec<String>) {
        use pn_model::fence::{FILES, is_path};
        match v {
            Value::String(s) if pn_model::fence::WORDS.contains(&key) || s.trim().is_empty() => {}
            Value::String(s) if is_path(s) => out.push(s.clone()),
            // a name with a folder or an ending; a name alone can be one of the library
            Value::String(s) if FILES.contains(&key) && !s.contains(':') && (s.contains('/') || !file_ext(s).is_empty()) => {
                if s.contains('/') || abs_path(s).exists() {
                    out.push(s.clone())
                }
            }
            Value::Array(l) => l.iter().for_each(|x| walk(key, x, out)),
            Value::Object(o) => o.iter().for_each(|(k, x)| walk(k, x, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    match tool {
        // the paths of the interface are no files, nor are the addresses of OSC
        "ui_control" => {}
        "device" => args.as_object().into_iter().flatten().filter(|(k, _)| *k != "control").for_each(|(k, v)| walk(k, v, &mut out)),
        _ => walk("", args, &mut out),
    }
    out
}
/// A call that writes files of its own, or moves some. (What the queue renders is another thing.)
pub(crate) fn writes(app: &App, tool: &str, args: &Value) -> bool {
    let op = args["op"].as_str().unwrap_or("");
    let named = |x: &&PathArg| matches!(x.role, Write(_) | Into | Moved) && !values(x, args).is_empty();
    let _ = app;
    PATHS.iter().filter(|x| x.tool == tool && (x.ops.is_empty() || x.ops.contains(&op))).any(|x| named(&x)) || matches!((tool, op), ("project", "save" | "save_as" | "save_copy" | "archive" | "seal") | ("media_ingest", _) | ("still_export", "markers" | "clips" | "times"))
        // (a cover that it proposes, beside the movie)
        || (tool, op) == ("deliver", "upload")
        || (tool, op) == ("review", "sync") && args["service"].is_string()
}
/// The name of a file that is written: with only one ending it may be left out.
pub(crate) fn ended(f: PathBuf, exts: &[&str]) -> PathBuf {
    match exts {
        [one] if f.extension().is_none() && !f.is_dir() => f.with_extension(one),
        _ => f,
    }
}
/// Where a call writes: its `path`.
pub(crate) fn target(a: &Args, exts: &[&str]) -> Result<PathBuf> {
    Ok(ended(abs_path(a.need("path")?), exts))
}
/// A file that this session wrote, as it left it.
pub struct Made {
    seen: Seen,
    /// Only while this project is open (its uuid).
    of: Option<String>,
    /// By an agent, not by the person in the window.
    agent: bool,
}
/// Files that this session wrote, as it left them: what was changed since is somebody else's, what an earlier session left is not this one's.
/// `before`: what anybody has made here, also what jobs of this project's queue wrote earlier (a person, or the command line, asks). Without it: what an agent's own call
/// has written, that very file; whatever else lies there is the person's, also what they have rendered a minute ago.
fn made_by(app: &App, f: &Path, before: bool) -> bool {
    let me = guard::plain(f);
    let left = |m: &Made| Seen::of(&me) == Some(m.seen) && m.of.as_ref().is_none_or(|u| *u == app.project().uuid) && (before || m.agent);
    let (own, others) = app.made.lock().get(&me).map_or((false, false), |m| (left(m), m.of.as_ref().is_some_and(|u| *u != app.project().uuid)));
    // (the file of a project belongs to that project, whoever of this session has saved it)
    let project = file_ext(&me.to_string_lossy()) == "pounce";
    if own || !others && !project && pn_base::output::is_agents(f, app.session) {
        return true;
    }
    if !before {
        return false;
    }
    // what a job wrote, not where one that waits is going to write
    let ex = &app.engine.exporter;
    // a file is younger than the end of the job that wrote it, or another one than the command left
    let written = std::fs::symlink_metadata(&me).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(i64::MAX, |d| d.as_secs() as i64);
    let p = app.project();
    let earlier = p.queue.iter().filter_map(|j| ex.status(j.id));
    let done: Vec<_> = ex.list().into_iter().chain(earlier).filter(|s| s.state == JobState::Done && !s.path.is_empty() && (s.ended == 0 || written <= s.ended + 2)).flat_map(|s| s.files.into_iter().chain([s.path])).map(|f| guard::plain(Path::new(&f))).collect();
    // an image sequence is named after its frames
    let frame_of = |p: &Path| p.parent() == me.parent() && file_stem(&me.to_string_lossy()).rsplit_once('.').is_some_and(|(a, n)| n.len() >= 6 && n.bytes().all(|b| b.is_ascii_digit()) && a == file_stem(&p.to_string_lossy()));
    // the sound of OP-Atom lies beside its pictures
    let sound_of = |p: &Path| file_stem(&me.to_string_lossy()).rsplit_once("_a").and_then(|x| x.1.parse::<usize>().ok()).is_some_and(|n| guard::plain(&pn_media::atom_sound(p, n)) == me);
    done.iter().any(|p| *p == me || frame_of(p) || sound_of(p))
}
/// Anybody has made it in this session.
pub(crate) fn made_here(app: &App, f: &Path) -> bool {
    made_by(app, f, true)
}
pub(crate) fn made(app: &App, f: &Path) -> bool {
    made_by(app, f, !pn_model::actor().starts_with("agent:"))
}
/// Unsaved work is open, and nobody can tell whether this is its film: a person may say that it is.
fn may_be_its_film(app: &App, f: &Path) -> bool {
    let doc = &app.engine.doc;
    let work = doc.taken_up().filter(|_| doc.path().is_none());
    work.and_then(|w| pn_model::saves::found(&w)).is_some_and(|w| w.maybe.iter().any(|x| guard::same(x, f)))
}
/// Why an agent replaces a file never, whoever allowed it to replace files: it is another project, or belongs to one (its lock, its backups, its media
/// and what lies among them). What this session made itself is its own.
pub(crate) fn theirs(app: &App, f: &Path) -> Option<String> {
    if !f.is_file() || made_by(app, f, false) {
        return None;
    }
    let me = guard::plain(f);
    if is_own(app, f) {
        return None;
    }
    let starts = |n: usize| pn_base::bounded::head(f, n).unwrap_or_default();
    if may_be_its_film(app, &me) {
        return None;
    }
    if file_ext(&me.to_string_lossy()) == "pounce" || starts(400).starts_with(b"{") && String::from_utf8_lossy(&starts(400)).contains("\"pounce") {
        let doc = &app.engine.doc;
        let copy = doc.path().is_none() && doc.taken_up().is_some() && pn_model::identity::identity(&me).is_some_and(|i| i.0 == doc.uuid());
        return Some(if copy { "the work that is open is not of it: it is another copy of the same template or film".into() } else { "it is another project".to_string() });
    }
    let part = |c: &str| c.starts_with('.') && (c.ends_with(".pounce.lock") || c.ends_with(".saves") && c.contains(".pounce") || c.ends_with(".shared") && c.contains(".pounce") || c.ends_with(".backups"));
    if me.components().any(|c| part(&c.as_os_str().to_string_lossy())) {
        return Some("it belongs to another project (its lock or its backups)".into());
    }
    crate::others::why(app, f, &me)
}
/// An agent calls, or stands behind what runs.
pub(crate) fn by_agent(app: &App) -> bool {
    pn_model::actor().starts_with("agent:") || app.activity.driver().is_some()
}
/// It is the person's own doing, in the window.
pub(crate) fn by_hand(app: &App) -> bool {
    pn_model::actor() == "person" && app.activity.driver().is_none()
}
/// Folders that the files of agents go into without a question: that of the project, the temporary one, those that the person has given them (Settings > Agent,
/// `--folders`) and has just been asked about.
pub(crate) fn given(app: &App) -> ground::Given {
    ground::Given::new(writes_into(app).into_iter().chain(crate::rights::places()))
}
/// The folder for temporary files of this session. (Made when an agent is told of it; the system clears it away.)
pub fn passing() -> PathBuf {
    std::env::temp_dir().join(format!("Pounce {}", std::process::id()))
}
/// The folders that an agent is told of.
pub(crate) fn told_of(app: &App) -> Vec<PathBuf> {
    if let Err(e) = std::fs::create_dir_all(passing()) {
        logw!("files", "{}: {e}", passing().display())
    }
    writes_into(app)
}
pub(crate) fn writes_into(app: &App) -> Vec<PathBuf> {
    let own = own_place(app).parent().map(Path::to_path_buf);
    let set = [&app.limits, &app.session_limits].into_iter().flat_map(|l| l.read().folders().to_vec()).collect::<Vec<_>>();
    let more = if app.with_cargo.load(std::sync::atomic::Ordering::Relaxed) { pn_base::person::given() } else { vec![] };
    let works_in = pn_engine::chosen::all(&app.project());
    [passing()].into_iter().chain(own).chain(works_in).chain(set).chain(more).collect()
}
/// Who chooses where the files of a call go.
pub(crate) fn hand(app: &App, actor: &str, behind: bool) -> ground::Hand {
    match actor.strip_prefix("agent:") {
        None if actor == "person" && !behind => ground::Hand::Person,
        None if !behind => ground::Hand::Nobody,
        who if crate::rights::state(app, who.unwrap_or(""), crate::rights::Right::Place) == "allowed" => ground::Hand::Nobody,
        _ => ground::Hand::Agent(Arc::new(given(app))),
    }
}
/// The folders of a call that an agent needs somebody's word for: files go there that it has not been given.
pub(crate) fn elsewhere(app: &App, tool: &str, args: &Value) -> Vec<PathBuf> {
    let op = args["op"].as_str().unwrap_or("");
    let mut to = vec![];
    for x in PATHS.iter().filter(|x| x.tool == tool && (x.ops.is_empty() || x.ops.contains(&op)) && matches!(x.role, Write(_) | Into | Render)) {
        let named = values(x, args).into_iter().filter(|s| !s.trim().is_empty()).map(abs_path);
        // (the path of a job of photos is the folder that they go into, as the folder of photo op=export)
        let into = x.role == Into || x.role == Render && photo_job(tool, op, args);
        to.extend(named.filter_map(|f| if into { Some(f) } else { f.parent().map(Path::to_path_buf) }))
    }
    if tool == "render" && to.is_empty() {
        let p = &*app.project();
        let of = |j: &RenderJob| Some(pn_engine::job::output_path(j, p, pn_engine::job::sequence(p, j)?).parent()?.to_path_buf());
        match op {
            "add" => to.extend(of(&pn_engine::job::draft(p))),
            "start" => {
                let ids: HashSet<Id> = args["jobs"].as_array().into_iter().flatten().chain([&args["job"]]).filter_map(crate::tools::render::job_id).collect();
                to.extend(p.queue.iter().filter(|j| ids.is_empty() || ids.contains(&j.id)).filter_map(of))
            }
            _ => {}
        }
    }
    // (files are made there by themselves from then on)
    if (tool, op) == ("media_location", "set") {
        let p = app.project();
        to.extend(args["values"].as_object().into_iter().flatten().filter_map(|(_, x)| pn_model::places::folder(&p, x.as_str()?.trim())))
    }
    if to.is_empty() {
        return to;
    }
    let (given, mut out) = (given(app), vec![]);
    for d in to {
        // (what is closed for everybody is refused with its reason, not asked about; what is Pounce's own has rules of its own)
        let me = guard::plain(&d);
        if !given.holds(&me) && guard::reserved(&d).is_none() && guard::closed(&d).is_none() && !out.contains(&d) {
            out.push(d)
        }
    }
    out
}
/// May this file be written? `overwrite`: the call agreed to replace what is there.
pub(crate) fn allowed(app: &App, f: &Path, overwrite: bool) -> Result<()> {
    let p = app.project();
    if let Some(why) = guard::never(&p, f) {
        bail!("cannot write {}: {why}; choose another place", f.display());
    }
    if std::fs::symlink_metadata(f).is_ok() {
        if let Some(why) = by_agent(app).then(|| theirs(app, f)).flatten() {
            bail!("cannot write {}: it exists and is not replaced, {why}; choose another name", f.display());
        }
        ensure!(overwrite, "{} exists; pass overwrite=true to replace it, or choose another name", f.display());
        pn_base::output::changeable(f).with_context(|| format!("cannot write {}", f.display()))?;
        // a person picked this very file in a panel that asked
        if let Some(why) = guard::among_recordings(&p, f, |x| made(app, x)).filter(|_| !by_hand(app)) {
            bail!("cannot write {}: {why}; choose another name", f.display());
        }
        if let Some(why) = original(app, f) {
            bail!("cannot write {}: {why}; choose another name", f.display());
        }
    }
    Ok(())
}
/// Why a file is the only one of its kind: a camera recorded it. Nobody replaces that, also where no project knows it.
pub(crate) fn original(app: &App, f: &Path) -> Option<String> {
    if made(app, f) {
        return None;
    }
    pn_media::recorded_by(f).map(|c| format!("it is an original, recorded by {c}"))
}
fn fits(f: &Path, exts: &[&str]) -> Result<()> {
    let name = f.to_string_lossy();
    ensure!(
        exts.is_empty() || exts.contains(&file_ext(&name).as_str()),
        "cannot write {}: what is written there needs a name that ends in {}",
        f.display(),
        exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" or ")
    );
    Ok(())
}
/// Files and folders that a call reads, or that it makes the project remember.
fn read_from(tool: &str, op: &str, args: &Value) -> Vec<PathBuf> {
    let mine = PATHS.iter().filter(|x| x.tool == tool && (x.ops.is_empty() || x.ops.contains(&op)) && matches!(x.role, Read | Refer));
    // (the state of another file: "timeline:3@/path/of/a.pounce")
    let of = |s: &str| s.split_once('@').map(|x| x.1).filter(|f| f.starts_with(['/', '~', '.'])).unwrap_or(s).to_string();
    let all = mine.flat_map(|x| values(x, args).into_iter().filter(|s| !s.trim().is_empty()).map(of).collect::<Vec<_>>());
    all.chain(mentioned(tool, args)).map(|s| abs_path(&s)).collect()
}
/// Files and folders that a call opens: what it reads, and the folders that it writes into.
pub(crate) fn reached(tool: &str, op: &str, args: &Value) -> Vec<PathBuf> {
    let files = by_role(tool, op, args, &|r| matches!(r, Write(_) | Render)).into_iter().filter_map(|f| f.parent().map(Path::to_path_buf));
    read_from(tool, op, args).into_iter().chain(files).chain(by_role(tool, op, args, &|r| r == Into)).collect()
}
/// Before a command runs: every file it names is one it may write, and what it reads is a file or a folder (a pipe is waited for without an end, and a device
/// has none).
pub(crate) fn admit(app: &App, t: &ToolDef, a: &Args) -> Result<()> {
    // (which folders an agent has is asked behind this, where a person can give one: `rights`)
    ground::by(if by_hand(app) { ground::Hand::Person } else { ground::Hand::Nobody }, || admitted(app, t, a))
}
fn admitted(app: &App, t: &ToolDef, a: &Args) -> Result<()> {
    for f in read_from(t.name, a.op(), a.raw()) {
        if std::fs::metadata(&f).is_ok_and(|m| !m.is_file() && !m.is_dir()) {
            bail!("cannot read {}: it is a pipe, a device or a socket, not a file", f.display())
        }
    }
    let into = PATHS.iter().filter(|x| x.tool == t.name && x.role == Into && (x.ops.is_empty() || x.ops.contains(&a.op())));
    // (one folder, or several)
    for f in into.flat_map(|x| values(x, a.raw())).filter(|s| !s.trim().is_empty()).map(abs_path) {
        if let Some(why) = guard::closed(&f) {
            bail!("cannot write into {}: {why}; choose another folder", f.display())
        }
    }
    let moved = PATHS.iter().filter(|x| x.tool == t.name && x.role == Moved && x.ops.contains(&a.op()));
    for f in moved.filter_map(|x| a.str(x.arg)).map(abs_path) {
        if let Some(h) = pn_model::lock::holder(&f) {
            bail!("{} is open in {h}; nothing was done", f.display())
        }
    }
    for (f, exts) in written(t.name, a.op(), a.raw()) {
        // a shot folder is a folder: what is written into it is asked for file by file (`put`)
        if (t.name, a.op(), a.str("format")) == ("interchange", "export", Some("vfx")) {
            if let Some(why) = guard::closed(&f) {
                bail!("cannot write into {}: {why}; choose another folder", f.display())
            }
            continue;
        }
        fits(&f, exts)?;
        // several tracks become files named after their languages: it asks for all of them before it writes the first
        if (t.name, a.op()) == ("subtitle", "export") {
            continue;
        }
        // another project's file belongs to whoever has it open
        if let Some(h) = (exts == PROJECT).then(|| pn_model::lock::holder(&f)).flatten().filter(|_| t.name != "project") {
            bail!("{} is open in {h}; nothing was written. choose another name", f.display())
        }
        // saving the open project under its own name is saving it
        if t.name == "project" && matches!(a.op(), "save" | "save_as") && is_own(app, &f) {
            continue;
        }
        allowed(app, &f, a.bool("overwrite") == Some(true))?
    }
    Ok(())
}
/// A file may be written by `put`: asked of every one of many before the first is written.
pub(crate) fn may_put(app: &App, a: &Args, f: &Path) -> Result<()> {
    allowed(app, f, a.bool("overwrite") == Some(true))?;
    // the name that is written, whatever the one was that the call gave: nobody was asked about this one
    ensure!(!foreign(app, f) || crate::rights::was_granted(f), "cannot replace {}: it was not made by this session, or was changed since, and nobody was asked about it; nothing was written there", f.display());
    Ok(())
}
/// Writes a file for a command: the whole of it or nothing, and nothing that was not agreed to is replaced.
pub(crate) fn put(app: &App, a: &Args, f: &Path, data: &[u8]) -> Result<()> {
    put_by(app, a, f, |write| write(data))
}
/// Writes a piece of a file, behind those before it.
pub(crate) type Write<'a> = &'a mut dyn FnMut(&[u8]) -> Result<()>;
/// The same of a file that is made piece by piece.
pub(crate) fn put_by(app: &App, a: &Args, f: &Path, make: impl FnOnce(Write) -> Result<()>) -> Result<()> {
    let overwrite = a.bool("overwrite") == Some(true);
    let there = Seen::of(f);
    may_put(app, a, f)?;
    if let Some(d) = f.parent().filter(|d| !d.is_dir()) {
        bail!("cannot write {}: there is no folder {}; make it first (project_manager op=folder, to = the folder it goes into, name)", f.display(), d.display())
    }
    let o = pn_base::output::Output::create(f, if overwrite { Taken::OnlyOrFail(there) } else { Taken::Fail })?;
    let mut at = 0;
    make(&mut |b| {
        o.write_all_at(b, at).with_context(|| format!("cannot write {}", f.display()))?;
        at += b.len() as u64;
        Ok(())
    })?;
    o.commit_exactly()?;
    remember(app, f);
    makers::wrote(f);
    Ok(())
}
/// Puts a file that a command made aside where it belongs, as `put` writes one: whole or not at all, and nothing that was not agreed to is replaced. (A
/// clone where the disk makes one: no byte is copied.)
pub(crate) fn put_from(app: &App, a: &Args, from: &Path, f: &Path) -> Result<()> {
    let there = Seen::of(f);
    may_put(app, a, f)?;
    let taken = if a.bool("overwrite") == Some(true) { Taken::OnlyOrFail(there) } else { Taken::Fail };
    pn_base::output::Output::clone_of(f, from, taken)?.commit_exactly()?;
    remember(app, f);
    Ok(())
}
pub(crate) fn remember(app: &App, f: &Path) {
    remember_of(app, f, None)
}
/// The file of a project, or of a copy of it: this session's as long as that project is the open one.
pub(crate) fn remember_of(app: &App, f: &Path, uuid: Option<String>) {
    let me = guard::plain(f);
    if let Some(seen) = Seen::of(&me) {
        let mut g = app.made.lock();
        let of = uuid.or_else(|| g.get(&me).and_then(|m| m.of.clone()));
        g.insert(me, Made { seen, of, agent: by_agent(app) });
    }
}
/// Where the file of the open project is: where it was moved to while it was open. Empty: it has none.
pub(crate) fn own_place(app: &App) -> PathBuf {
    match app.engine.doc.whereabouts() {
        pn_model::Whereabouts::Moved(to) => to,
        _ => app.engine.doc.path().unwrap_or_default(),
    }
}
/// The open project's own file: saving it there replaces nothing.
fn is_own(app: &App, f: &Path) -> bool {
    let own = own_place(app);
    !own.as_os_str().is_empty() && guard::same(&own, f)
}
/// The file of a project that is written as it is saved: it becomes this session's when it was not there, or was this session's before. That the open
/// project is saved into its own file does not make the file one to replace.
pub(crate) fn fresh(app: &App, f: &Path) -> bool {
    std::fs::symlink_metadata(f).is_err() || made_by(app, f, false)
}
/// Unsaved work goes back into its own file, as long as it is what is open.
pub(crate) fn own_file(app: &App, f: &Path, uuid: &str) {
    let me = guard::plain(f);
    if let Some(seen) = Seen::of(&me) {
        app.made.lock().insert(me, Made { seen, of: Some(uuid.into()), agent: true });
    }
}
/// There is a file that an agent needs somebody's word to replace.
pub(crate) fn foreign(app: &App, f: &Path) -> bool {
    by_agent(app) && f.exists() && !made_by(app, f, false)
}
/// Why a file is not moved, renamed or removed, whatever right there is: it is Pounce's own, or a camera recorded it. Only the person in the window
/// may. `pounce call` in the shell of an agent is the command line like any other, nothing tells them apart: so it holds there too, and for whatever
/// operates the window in place of the person.
pub(crate) fn fixed(app: &App, f: &Path) -> Option<String> {
    if by_hand(app) {
        return None;
    }
    f.parent().and_then(guard::reserved).or_else(|| original(app, f))
}
/// What a call replaces that this session did not make, wherever it lies: an agent needs somebody's word for it (`rights`).
pub fn replaces(app: &App, tool: &str, args: &Value) -> Vec<PathBuf> {
    let saved = |f: &Path| tool == "project" && matches!(args["op"].as_str(), Some("save" | "save_as")) && is_own(app, f);
    let mut out: Vec<PathBuf> = replaced(app, tool, args);
    // what may never be written is refused by the command itself, with the reason
    out.retain(|f| f.exists() && !saved(f) && !made_by(app, f, false) && allowed(app, f, true).is_ok() && theirs(app, f).is_none());
    out
}
/// `render op=add` of photos: a job that writes into the folder that `path` names.
fn photo_job(tool: &str, op: &str, args: &Value) -> bool {
    (tool, op) == ("render", "add") && !args["photos"].is_null()
}
/// The arguments are those the command gets (`rights::needed` unwraps).
fn replaced(app: &App, tool: &str, args: &Value) -> Vec<PathBuf> {
    let p = &*app.project();
    let op = args["op"].as_str().unwrap_or("");
    let agreed = args["overwrite"] == true;
    // a job of photos is photo op=export of the queue: its folder is `path`, what the writer takes is in `values` (and the preset), overwrite also there
    let photos = photo_job(tool, op, args);
    let said = if photos { &args["values"] } else { args };
    // `again` replaces what earlier exports made of these photos: the person is asked about those, as about what `overwrite` replaces
    let again = (photos || (tool, op) == ("photo", "export")) && said["again"] == true && !agreed && said["overwrite"] != true;
    if tool != "render" && !agreed && !again {
        return vec![];
    }
    if photos && !(agreed || said["overwrite"] == true || again) {
        return vec![];
    }
    if tool == "still_export" && op != "plan" || (tool, op) == ("photo", "export") || photos {
        // which names it gives is known when it runs: every picture of its kind that is there may be one of them (of `again`, those that were made of photos)
        let format = if photos {
            let preset = || crate::tools::photo_presets().into_iter().find(|p| args["preset"].as_str().is_some_and(|n| p.id == n || p.name == n)).and_then(|p| p.values.get("format").and_then(Value::as_str).map(str::to_string));
            args["values"]["format"].as_str().map(str::to_string).or_else(preset)
        } else {
            args["format"].as_str().map(str::to_string)
        };
        let ext = match format.as_deref() {
            None => if tool == "still_export" { "png" } else { "jpg" },
            Some(f) => if tool == "still_export" { f } else { crate::tools::photo_ending(f) },
        };
        let here = args[if photos { "path" } else { "folder" }].as_str().map(abs_path).and_then(|d| std::fs::read_dir(d).ok());
        let all = here.into_iter().flatten().flatten().map(|e| e.path()).filter(|f| file_ext(&f.to_string_lossy()) == ext);
        return all.filter(|f| !again || crate::tools::photo_made(f)).collect();
    }
    // several files are named after the one that is given
    if tool == "interchange" {
        return crate::tools::interchange::names(app, args);
    }
    if tool == "render" {
        let of = |j: &RenderJob| -> Vec<PathBuf> {
            let Some(s) = pn_engine::job::sequence(&app.project(), j).cloned() else { return vec![] };
            let path = pn_engine::job::output_path(j, p, &s);
            let mut v: Vec<PathBuf> = pn_engine::job::replaces(&path, j, &app.project(), &s).into_iter().map(|f| f.0).collect();
            v.push(path);
            v
        };
        // the pictures of a sequence have numbers
        let still = |v: &Value| v["kind"] == "still";
        let frames = |f: PathBuf| -> Vec<PathBuf> {
            let seq = PICTURES.contains(&file_ext(&f.to_string_lossy()).as_str()) && !still(&args["settings"]) && !still(&args["values"]);
            let mut v = if seq { pn_engine::export::frames_of(&f) } else { vec![] };
            v.push(f);
            v
        };
        // a name that is taken may be replaced by what the job says of itself, where the call says nothing (`render::agreed`)
        use pn_engine::naming::Collision;
        let silent = args["overwrite"].is_null() && args["keep_both"].is_null();
        let by_itself = |j: &RenderJob| silent && Collision::of(j) == Collision::Replace;
        let said = |v: &Value| {
            let at = schemas::job().def("collision").and_then(|d| d.choices.iter().position(|c| *c == "replace"));
            silent && (v["collision"] == "replace" || at.is_some_and(|n| v["collision"].as_f64() == Some(n as f64)))
        };
        let draft = pn_engine::job::draft(p);
        let add = agreed || by_itself(&draft) || said(&args["values"]) || said(&args["settings"]);
        let all: Vec<PathBuf> = match (op, args["path"].as_str()) {
            ("add", Some(f)) if add => std::iter::once(abs_path(f)).chain(crate::tools::render::of_new_job(app, args).unwrap_or_default()).collect(),
            ("add", None) if add => of(&draft),
            // (what its pictures replace is gone, whatever the call is called)
            ("patch", Some(f)) => vec![abs_path(f)],
            ("start", _) => {
                let one = |v: &Value| crate::tools::render::job_id(v);
                let ids: HashSet<Id> = args["jobs"].as_array().into_iter().flatten().chain([&args["job"]]).filter_map(one).collect();
                p.queue.iter().filter(|j| (ids.is_empty() || ids.contains(&j.id)) && (agreed || by_itself(j))).flat_map(of).collect()
            }
            _ => vec![],
        };
        let mut seen = HashSet::new();
        return all.into_iter().flat_map(|f| if op == "start" { vec![f] } else { frames(f) }).filter(|f| seen.insert(f.clone())).collect();
    }
    written(tool, op, args).into_iter().map(|x| x.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Arguments that are text but no path. A new name goes here, or into PATHS with what it is for.
    const NO_PATH: &[&str] = &[
        "parts", // (words of a cover, and a preset of titles)
        "small", "style",
        // (what a plug-in remembers, and a score that an instrument plays)
        "score",
        // (ids of jobs whose files of more than one name are read: `deliver op=node_add allow`)
        "allow",
        "sync", "flags", "artist", "copyright", "within", "state", "crossfade", "link", "ref", "of", "layer", "amounts", "graph",
        // (the cards of cameras, beside the recording of a switcher: a role in PATHS)
        "originals",
        "config", "view", "looks", "from_seq", "to_seq", "choose", "notes", "extract", "occluder", "export", "password", "after", "album", "args", "around", "aspect", "at", "audio_track", "before", "bin", "camera", "checksum", "clip", "clips", "color", "delta", "dt", "dur", "edits", "fields", "fill", "format", "from",
        "fx", "fxs", "gesture", "group", "handles", "id", "ids", "in", "items", "job", "jobs", "key", "keys", "kind", "label", "language", "languages", "lut_input", "lut_output", "match", "media",
        "name", "node", "nodes", "note", "object", "objects", "offset", "ops", "out", "panel", "param", "params", "parent", "overlays", "patch", "points", "positions", "preset", "project", "query", "rate", "reference", "rolling_shutter",
        "settings", "source", "sources", "space", "still", "target", "targets", "text", "timed_for", "timeline", "to", "track", "tracks", "type", "value", "values", "what", "window", "windows", "write", "op",
        "look", "lut", "files", "folder", "volume", "search", "a", "b", "path", "paths", "folders", "version",
        "about", "actor", "add", "author", "brief", "bus", "by", "columns", "device", "encoding", "end", "exclude", "hints", "icon", "kinds", "library", "like", "limits", "lines", "more", "movie",
        "music", "music_tracks", "must", "names", "off", "only", "plan", "profanity", "recipe", "remove", "require", "review", "rules", "run", "shape", "shapes", "spans", "start", "steps", "suite",
        "angle", "angles", "category", "comp", "cuts", "expression", "follower", "intro", "loader", "outro", "port", "runs", "multicam", "pass", "sound_angle", "sounds", "swap", "task", "template", "texts", "timelines", "title", "tool", "until", "with", "words",
        "align", "with_type", "every", "metrics",
        "bottom", "cells", "colors", "curve", "curve_in", "curve_out", "duration", "find", "gap", "gaps", "keep", "left", "length", "longer", "post", "pre", "ratio", "right", "segments", "shorter", "smooth", "sort",
        "source_at", "step", "top", "transition", "transition_length", "trim_ends",
        "report", "also", "sections", "bundle", "keywords", "range", "sound_in", "sound_out",
        "glossary", "known", "provider", "instead",
        "filter", "frame", "shared", "def", "thumbnail", "min", "of", "marker",
        "anyway", "hash", "jump", "section", "chart", "display",
        "code", "mark", "page", "script", "border_shape", "border_words",
        "expr", "file", "fonts", "mapping",
        "control", "command", "profile", "on", "url", "sound", "show", "scopes", "request",
        "guides", "changes", "role", "choices", "long", "short", "watch", "pattern", "prefer",
        "seqs", "recovery", "base", "resolve", "character",
        "why", "phase",
        // (names of presets of exports, the mask of a node, and a watermark, whose picture has its role above)
        "presets", "mask", "watermark",
        // (voices by their ids; the name of a person whose voice it is, the day that they agreed and what for)
        "voice", "who", "when", "for",
        // (stars of photos by their paths, which have their role above; a size of paper)
        "ratings", "paper", "new_album",
        // (the certificate of a cinema's device and one's own signer, which have their role above; the time code of a recording; variants of a USD file and the prim whose they are)
        "cert", "signer", "timecode", "set", "choice", "prim",
        // (the photos of a job of the render queue, by their ids or their album: its folder is `path`, which has its role above)
        "photos",
        // (what a graphic of an OGraf template does when: play, stop, update, custom, at seconds of its clip; its template has its role above)
        "actions",
        // (which model answers in the assistant's column, and how much it thinks: names)
        "model", "effort",
        // (what a provider is to make, in words, and what that costs; where a version is reviewed: the name of a provider or of a service)
        "prompt", "cost", "service",
        // (moments for replays; what lies over their cuts: media of the project)
        "marks", "stinger",
        // (a copy of a film that a service made beside it, which has its role above)
        "copy",
        // (readings of a probe, which have their role above; places of a tape)
        "readings", "list",
    ];
    /// Names that are paths wherever they stand: every command with one says what it is for.
    const ALWAYS: &[&str] = &["path", "paths", "folder", "folders", "file", "files", "dir", "dirs", "volume", "search", "lut", "look"];
    fn textual(p: &Value) -> bool {
        let t = |v: &Value| matches!(v["type"].as_str(), Some("string" | "object")) || v["type"].is_array() || v["anyOf"].is_array() || v["$ref"].is_string();
        p["enum"].is_null() && (t(p) || p["type"] == "array" && t(&p["items"]))
    }
    /// E-1: no path argument without a role, none in the table that is not there, and no text that nobody classified.
    #[test]
    fn every_path_argument_has_a_role() {
        let of = |t: &str, arg: &str| PATHS.iter().any(|x| x.tool == t && (x.arg == arg || x.arg.starts_with(&format!("{arg}."))));
        let mut n = 0;
        // all that is missing, not the first
        let mut open = vec![];
        for t in tools::all() {
            let s = t.input_schema();
            for (k, v) in s["properties"].as_object().unwrap() {
                if !textual(v) {
                    continue;
                }
                n += 1;
                if !NO_PATH.contains(&k.as_str()) {
                    open.push(format!("{}.{k} ({}): is it a path? Put it into files::PATHS or into this test's list", t.name, v["description"].as_str().unwrap_or("")));
                }
                let about = v["description"].as_str().unwrap_or("").to_lowercase();
                let says = ["file", "folder", "directory", "disk"].iter().any(|w| about.split(|c: char| !c.is_alphanumeric()).any(|x| x == *w));
                // an interface element's path, ui_control's, is the one that is none
                let none = matches!((t.name, k.as_str()), ("ui_control", "path") | ("track", "folder" | "tracks") | ("frame_get", "ids") | ("grade", "album") | ("subtitle", "encoding") | ("deliver", "id" | "allow") | ("comp", "set" | "choice")
                    // (the LUT of a live grade is written by lut op=export, which has its role and is held to it)
                    | ("capture", "path"));
                if !(none || of(t.name, k) || !(ALWAYS.contains(&k.as_str()) || says && k != "op")) {
                    open.push(format!("{}.{k} is a path ('{about}') without a role in files::PATHS", t.name));
                }
            }
        }
        assert!(open.is_empty(), "{} arguments:\n{}", open.len(), open.join("\n"));
        assert!(n > 200, "{n}");
        for x in PATHS {
            let t = find(x.tool).unwrap_or_else(|| panic!("no tool {}", x.tool));
            let s = t.input_schema();
            let top = x.arg.split('.').next().unwrap();
            assert!(!s["properties"][top].is_null(), "{}.{} is not an argument", x.tool, x.arg);
            assert!(x.ops.iter().all(|o| t.ops.contains(o)), "{}: {:?}", x.tool, x.ops);
            if let Write(_) = x.role {
                assert!(!t.read_only, "{} writes a file and says that it only reads", x.tool);
                assert_eq!(s["properties"]["overwrite"]["type"], "boolean", "{} can write {}: it needs the argument overwrite", x.tool, x.arg);
            }
        }
    }
    /// Commands write through `put` (or a writer with rules of its own, listed here), so that the rule cannot be forgotten.
    #[test]
    fn files_are_written_in_one_place() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        // (file, how often): library files under names that are free, the queue's folder, project files of the model
        let known: &[(&str, &str, usize)] = &[
            // what may lie there is said of every one of them in tests/places.rs
            // settings of other programs: only after the person has seen what is written, over the very file that was read
            ("assistants.rs", "Output::create(", 1),
            // (the assistant of the window: what is kept of it, the settings of its server for as long as it starts, the file that opens Terminal; all in Pounce's own folder)
            ("chat/kept.rs", "write_atomic(", 1),
            ("chat/mod.rs", "remove_file(", 3),
            ("chat/program.rs", "OpenOptions", 2),
            ("chat/program.rs", "remove_file(", 1),
            ("chat/program.rs", "write_atomic(", 1),
            ("audit.rs", "OpenOptions", 1),
            ("audit.rs", "fs::rename(", 1),
            // (the log of a project that is locked with a key is sealed as its file is, or not kept)
            ("audit.rs", "write_atomic(", 1),
            ("audit.rs", "remove_file(", 1),
            // (controls, hooks and scripts of this Mac: Pounce's own, in the library)
            ("control/map.rs", "write_atomic(", 1),
            ("hooks.rs", "write_atomic(", 1),
            // (a script of a hook as it was reviewed, for as long as it runs)
            ("hooks.rs", "Output::create(", 1),
            ("hooks.rs", "Output::own(", 1),
            ("scripts/mod.rs", "remove_file(", 1),
            ("scripts/mod.rs", "write_atomic(", 1),
            ("scripts/mod.rs", "write_own(", 1),
            // (`put_by`, which `put` writes through: the same as `write_output`, piece by piece)
            ("files.rs", "Output::create(", 1),
            // (what a command made aside, put where it belongs: `put_from`)
            ("files.rs", "Output::clone_of(", 1),
            ("makers.rs", "write_atomic(", 1),
            // (Pounce's own: an installed panel, in the library of panels by its name, made from a part of this process beside it; the part, and the
            // folder of a panel that the person replaces or removes. Installed and removed by the person alone; what lies there: tests/places.rs)
            ("panels.rs", "fs::write(", 1),
            ("panels.rs", "fs::rename(", 1),
            ("panels.rs", "remove_dir_all(", 3),
            // (what the person has agreed to for each of them, in Pounce's own folder)
            ("panels.rs", "write_atomic(", 1),
            ("recent.rs", "remove_file(", 1),
            ("recent.rs", "write_atomic(", 2),
            ("steps.rs", "append_own(", 1),
            // (Pounce's own: steps that were put aside and are in the history again)
            ("steps.rs", "remove_file(", 1),
            ("steps.rs", "write_atomic(", 1),
            // (Pounce's own: steps of earlier sessions that cannot be read are put aside; the newest of those stay, and none of a project that is locked with a key)
            ("steps/kept.rs", "remove_file(", 2),
            ("steps/kept.rs", "rename_new(", 1),
            // (the library: a look of an ACES Metadata File as a LUT, never over anything)
            ("tools/amf.rs", "write_output(", 1),
            ("tools/color.rs", "rename_new(", 4),
            ("tools/color.rs", "save_image(", 2),
            ("tools/color.rs", "write_output(", 1),
            ("tools/color.rs", "write_own(", 2),
            ("tools/daw.rs", "Output::create(", 1),
            ("tools/daw.rs", "remove_dir_all(", 1),
            ("tools/interchange.rs", "Output::create(", 1),
            ("tools/library.rs", "write_output(", 2),
            ("tools/macros.rs", "rename_new(", 1),
            ("tools/macros.rs", "write_own(", 1),
            // (Pounce's own: which copies of a film were brought in)
            ("cloud.rs", "write_atomic(", 1),
            // (Pounce's own: providers as the person has read them, what they are given and give while they run, what they may and have spent)
            ("providers.rs", "File::create(", 1),
            ("providers.rs", "fs::copy(", 1),
            ("providers.rs", "fs::rename(", 2),
            ("providers.rs", "fs::write(", 2),
            ("providers.rs", "remove_dir_all(", 1),
            ("providers.rs", "write_atomic(", 1),
            // (what a provider made: new names in the folder Generated beside the project)
            ("tools/generate.rs", "Output::clone_of(", 1),
            // (beside the project, under a name that is free, taken before it is written: two pieces composed at once are two files; of a rehearsal among
            // what goes by itself)
            ("tools/score.rs", "OpenOptions", 1),
            ("tools/score.rs", "write_wav(", 2),
            ("tools/story/cover.rs", "Output::create(", 1),
            // (a sound that comes with Pounce, beside the project)
            ("tools/sounds.rs", "Output::clone_of(", 1),
            ("tools/manage.rs", "remove_file(", 1),
            // (folders that a call made for copies that it did not finish, when they are empty)
            ("tools/manage.rs", "remove_dir(", 1),
            ("tools/manager.rs", "rename_new(", 4),
            ("tools/manager.rs", "write_atomic(", 2),
            ("tools/manager.rs", "write_output(", 5),
            ("tools/node_presets.rs", "write_atomic(", 1),
            ("tools/sizing.rs", "write_atomic(", 1),
            ("tools/packages.rs", "write_atomic(", 1),
            // (a photo that was just made and came into no album)
            ("tools/photo/merge.rs", "remove_file(", 1),
            // (Pounce's own: presets of exports of photos)
            ("tools/photo/out.rs", "write_own(", 1),
            ("tools/photo/out.rs", "rename_new(", 1),
            // (a copy of a catalogue that is in use, in a temporary folder that was made for it, and what is taken away of it again)
            ("tools/photo/moved/catalogue.rs", "fs::copy(", 1),
            ("tools/photo/moved/catalogue.rs", "remove_dir(", 1),
            ("tools/photo/moved/catalogue.rs", "remove_file(", 2),
            ("tools/photo/proof.rs", "write_atomic(", 1),
            // the history of photos, beside the project in the folder of the program
            ("tools/photo/past.rs", "OpenOptions", 1),
            ("tools/photo/past.rs", "write_atomic(", 1),
            ("tools/prefs.rs", "remove_file(", 1),
            ("tools/project.rs", "save_project(", 1),
            ("tools/snapshots.rs", "remove_file(", 1),
            ("tools/snapshots.rs", "write_atomic(", 1),
            // (Pounce's own: the recordings that tasks of the evaluation are made of, in the cache)
            ("tools/spelling.rs", "write_atomic(", 1),
            ("tools/story/eval.rs", "write_atomic(", 1),
            // (previews that are too large, and the sound of one that has been read: in the cache, under names of their own)
            ("tools/story/preview.rs", "remove_file(", 2),
            // (the comments of a review in the folder that was named for it, and Pounce's own: how they were when both sides were last the same)
            ("review_service.rs", "write_atomic(", 1),
            ("tools/review.rs", "write_atomic(", 1),
            ("tools/story/recipe.rs", "rename_new(", 1),
            ("tools/story/recipe.rs", "write_own(", 1),
            // (Pounce's own: what was reviewed on this Mac, and what was told by a project from elsewhere)
            ("tools/story/reviews.rs", "write_atomic(", 2),
            ("foreign_facts.rs", "write_atomic(", 1),
            ("tools/templates.rs", "rename_new(", 1),
            ("tools/templates.rs", "write_atomic(", 1),
            ("tools/templates.rs", "write_own(", 2),
            // (what comes of two files that went their ways: a project in a place that `path` was asked about, as save_as has)
            ("tools/together_files.rs", "serialize::prepare(", 1),
            ("tools/title_templates.rs", "rename_new(", 2),
            ("tools/title_templates.rs", "write_own(", 1),
            ("tools/usage.rs", "write_atomic(", 2),
            ("tools/vision.rs", "OpenOptions", 1),
            ("tools/vision/mask.rs", "remove_file(", 1),
            // (the picture of a wipe: a new name)
            ("tools/vision/wipe.rs", "write_output(", 1),
            ("versions.rs", "fs::rename(", 1),
            // (and the history of the photos of a project that is locked)
            ("versions.rs", "remove_file(", 2),
            ("versions.rs", "rename_new(", 1),
            ("updates.rs", "fs::copy(", 1),
            ("updates.rs", "rename_new(", 1),
            // (Pounce's own: the time of a look for new versions, and the mark of the version that has run, also when what the one before left could not be kept)
            ("updates.rs", "write_atomic(", 3),
            ("versions.rs", "write_atomic(", 3),
            ("tools/settings_files.rs", "write_own(", 1),
            ("tools/comp.rs", "write_own(", 1),
            ("tools/plug.rs", "write_own(", 2),
            ("tools/comp_more.rs", "write_own(", 1),
            // (displays: readings, LUTs and what was removed, in the library)
            ("calibration.rs", "rename_new(", 2),
            ("calibration.rs", "write_own(", 2),
            ("tools/calibrate.rs", "write_own(", 2),
        ];
        let calls = ["fs::write(", "File::create(", "OpenOptions", "write_atomic(", "write_output(", "write_own(", "append_own(", "Output::create(", "Output::own(", "Output::clone_of(", "fs::rename(", "fs::copy(", "sys::copy_file(", "save_image(", "write_wav(", "save_project(", "create_writer(", "serialize::prepare(", "rename_new(", "rename_exclusive(", "remove_file(", "remove_dir(", "remove_dir_all("];
        let mut files = vec![root.clone()];
        let mut seen: Vec<(String, &str, usize)> = vec![];
        while let Some(f) = files.pop() {
            if f.is_dir() {
                files.extend(std::fs::read_dir(&f).unwrap().flatten().map(|e| e.path()));
                continue;
            }
            let s = std::fs::read_to_string(&f).unwrap();
            let code = s.split("#[cfg(test)]").next().unwrap_or("");
            let name = f.strip_prefix(&root).unwrap().to_string_lossy().into_owned();
            // (modules of tests)
            if name.contains("/tests/") {
                continue;
            }
            for c in calls {
                let k = code.lines().filter(|l| !l.trim_start().starts_with("//")).map(|l| l.matches(c).count()).sum::<usize>();
                if k > 0 {
                    seen.push((name.clone(), c, k))
                }
            }
        }
        seen.sort();
        let mut want: Vec<(String, &str, usize)> = known.iter().map(|k| (k.0.to_string(), k.1, k.2)).collect();
        want.sort();
        assert_eq!(seen, want, "a command writes files on its own; use files::put");
    }
    /// What is written is compared with what was asked about: another name than that, and a file that the session did not leave like this.
    #[test]
    fn what_nobody_was_asked_about_is_not_replaced() {
        let d = std::env::temp_dir().join(format!("pn-files-asked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let app = App::new(pn_engine::Engine::with(Document::new(Project::default())));
        let a = Args::new(json!({"overwrite": true})).unwrap();
        let (theirs, asked) = (d.join("theirs.edl"), d.join("asked.edl"));
        for f in [&theirs, &asked] {
            std::fs::write(f, "somebody's").unwrap();
        }
        let needs = [(rights::Right::Replace, rights::On::file(&asked))];
        let write = |f: &Path| pn_model::acting_as("agent:t", || rights::granting(&needs, || put(&app, &a, f, b"new")));
        assert!(format!("{:#}", write(&theirs).unwrap_err()).contains("nobody was asked"));
        assert_eq!(std::fs::read(&theirs).unwrap(), b"somebody's");
        write(&asked).unwrap();
        // what it made itself is its own, until somebody changes it
        let own = d.join("own.edl");
        write(&own).unwrap();
        write(&own).unwrap();
        std::fs::write(&own, "changed by a person").unwrap();
        assert!(write(&own).is_err());
        // a person, and the terminal, decide on their own
        pn_model::acting_as("person", || put(&app, &a, &theirs, b"new")).unwrap();
        std::fs::remove_dir_all(d).unwrap();
    }
    // ---------------------------------------------------------------- the rule itself, for every operation that writes
    fn hash(f: &Path) -> Vec<u8> {
        std::fs::read(f).unwrap()
    }
    /// A camera of the composition that the recipes name.
    static CAMERA: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    /// For every (command, operation, argument) that writes a file: the other arguments, so that only the path decides.
    fn recipe(dir: &Path, tool: &str, op: &str) -> Value {
        match (tool, op) {
            // (two copies of one project)
            ("project", "merge") => json!({"base": dir.join("out/film.pounce"), "a": dir.join("out/film.pounce"), "b": dir.join("out/film.pounce")}),
            ("project", _) => json!({}),
            // where the subtitle is alone: the film is no film, and without a picture nothing is written
            ("frame_save", _) => json!({"op": "frame", "at": "1.5s"}),
            ("subtitle", _) => json!({"track": "S1"}),
            ("transcript", _) => json!({"id": "media:1"}),
            ("lut", "export") => json!({"clip": "clip:2", "size": 5}),
            ("lut", "convert") => json!({"lut": "builtin:teal_orange"}),
            ("grade", "cdl_export") => json!({"clips": ["clip:2"]}),
            ("grade", "amf_export") => json!({"clip": "clip:2"}),
            ("interchange", "export") => json!({"format": "fcpxml"}),
            ("history" | "help" | "prefs" | "diagnostics", _) => json!({}),
            ("render_preset", _) => json!({"id": "user:guarded"}),
            ("light_report", _) => json!({"timeline": "plain"}),
            ("model", "write") => json!({"id": "pounce.detail"}),
            ("media_ingest", _) => json!({"paths": [dir.join("foot/take.mov")], "to": dir.join("copies"), "import": false}),
            ("media_manage", "clone") => json!({"paths": [dir.join("foot/take.mov")], "to": dir.join("copies")}),
            ("media_manage", "ingest") => json!({"paths": [dir.join("foot/take.mov")], "to": dir.join("copies"), "preset": "guarded"}),
            ("conform", "report") => json!({"which": "all"}),
            ("conform", "edl") => json!({"kind": "preconformed"}),
            ("report", _) => json!({"list": "events"}),
            ("review", "publish") => json!({"movie": [dir.join("foot/take.mov")]}),
            ("review", _) => json!({}),
            ("project_package", "write") => json!({"media": "none"}),
            ("project_package", "handoff") => json!({}),
            ("project_template", "preset_export") => json!({"name": "guarded"}),
            ("project_template", "new") => json!({"template": "guarded", "discard": true}),
            ("project_template", _) => json!({"template": "guarded"}),
            ("snapshot", _) => json!({"id": "guarded"}),
            ("bin_file", _) => json!({"bin": "guarded"}),
            ("macro", _) => json!({"name": "guarded"}),
            ("device", "calibrate") => json!({"action": "report", "name": "guarded"}),
            ("device", _) => json!({"profile": "guarded"}),
            ("script", _) => json!({"lang": "python"}),
            ("library", "export") => json!({"keys": [pn_engine::library::shelf().own.iter().find(|o| o.name == "guarded").map(|o| o.key())]}),
            ("recipe", _) => json!({"id": "guarded"}),
            ("media_table", _) => json!({}),
            ("comp", "template_save") => json!({"comp": "guarded", "name": "guarded", "kind": "generator"}),
            ("comp", "export_camera" | "export_3d") => json!({"comp": "guarded", "node": CAMERA.load(std::sync::atomic::Ordering::Relaxed)}),
            ("comp", _) => json!({"comp": "guarded", "name": "guarded"}),
            ("title", _) => json!({"timeline": "plain", "clip": "clip:7", "name": "guarded"}),
            // (dynamic metadata of one frame, in a file of its own)
            ("color_manage", "dolby") => {
                let f = dir.join("foot/cm.xml");
                if !f.exists() {
                    std::fs::write(&f, "<DolbyLabsMDF version=\"4.0.2\"/>").unwrap();
                }
                json!({"path": f})
            }
            ("color_manage", "hdr10plus" | "hdrvivid") => {
                use pn_model::dynamic_hdr::{st2094_40, vivid};
                let f = dir.join(format!("foot/one.{}", if op == "hdr10plus" { "json" } else { "xml" }));
                if !f.exists() {
                    let bytes = if op == "hdr10plus" {
                        let light = st2094_40::Light { maxscl: [400, 300, 200], average_maxrgb: 50, distribution: st2094_40::PERCENTAGES[1].iter().map(|p| (*p, 4 * *p as u32)).collect(), fraction_bright_pixels: 0 };
                        let one = st2094_40::Metadata { version: 1, light: vec![light], tone: vec![None], ..Default::default() }.write().unwrap();
                        serde_json::to_vec(&st2094_40::to_json(&[one], "test", "1").unwrap()).unwrap()
                    } else {
                        let one = vivid::Metadata { oriented: vivid::VERSION_1, system_start_code: 1, minimum_maxrgb_pq: 12, average_maxrgb_pq: 1500, variance_maxrgb_pq: 300, maximum_maxrgb_pq: 3000, tone: None, saturation: None };
                        pn_interchange::vivid_to_xml(&[one.write().unwrap()]).unwrap()
                    };
                    std::fs::write(&f, bytes).unwrap();
                }
                json!({"path": f})
            }
            ("audio_process", "field_mix") | ("audio_bus", "objects") => json!({}),
            ("photo", _) => json!({"album": "guarded"}),
            // (the package and the device that the test made; the person's word for its keys is given in the test)
            ("deliver", "kdm") => {
                let day = |n: i64| pn_base::sys::local_time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 + n * 86400)[..10].to_string();
                json!({"path": dir.join("out/Plain.dcp"), "cert": dir.join("out/room.pem"), "window": [day(-1), day(7)]})
            }
            x => panic!("{x:?} writes a file: say here what else it needs, so that the rule is tested"),
        }
    }
    fn app(dir: &Path) -> Arc<App> {
        let r = FrameRate::new(25, 1);
        let mut p = Project { name: "guarded".into(), next_id: 100, ..Default::default() };
        let m = MediaItem { id: 1, name: "take.mov".into(), path: dir.join("foot/take.mov").to_string_lossy().into(), proxy_path: dir.join("foot/take.lrf").to_string_lossy().into(), ..Default::default() };
        let v = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 100, duration: Time::SECOND * 4, par: 1.0, ..Default::default() };
        let m = MediaItem { info: MediaInfo { duration: Time::SECOND * 4, video: vec![v], ..Default::default() }, ..m };
        let words = vec![Word::new(Time::SECOND, Time::SECOND * 2, "hello")];
        let m = MediaItem { transcripts: vec![Arc::new(Transcript { language: "en".into(), words, ..Default::default() })], ..m };
        p.media.insert(1, Arc::new(m));
        p.color.defaults.lut = dir.join("out/used.cube").to_string_lossy().into();
        let c = Clip { id: 2, media: 1, name: "take".into(), dur: r.from_frame(25), ..Default::default() };
        let t = Track { id: 3, clips: vec![Arc::new(c)], ..Default::default() };
        let mut sub = Clip { id: 4, kind: ClipKind::Title, dur: r.from_frame(50), ..Default::default() };
        sub.gen_params.set_text("text", "hello");
        let st = Track { id: 5, kind: TrackKind::Subtitle, clips: vec![Arc::new(sub)], ..Default::default() };
        let s = Sequence { id: 6, name: "one".into(), rate: r, width: 64, height: 64, video: vec![Arc::new(t)], subs: vec![Arc::new(st)], ..Default::default() };
        p.sequences.insert(6, Arc::new(s));
        // one that can be rendered: its media are none that can be read
        let mut title = Clip { id: 7, kind: ClipKind::Title, dur: r.from_frame(5), ..Default::default() };
        title.gen_params.set_text("text", "hello");
        let t = Track { id: 8, clips: vec![Arc::new(title)], ..Default::default() };
        p.sequences.insert(9, Arc::new(Sequence { id: 9, name: "plain".into(), rate: r, width: 64, height: 64, video: vec![Arc::new(t)], ..Default::default() }));
        p.active_sequence = 6;
        let app = App::new(pn_engine::Engine::new());
        app.engine.doc.reset(p);
        app.engine.doc.save(Some(&dir.join("out/film.pounce"))).unwrap();
        struct Settings;
        impl tools::prefs::PrefsHost for Settings {
            fn list(&self) -> Result<Vec<Value>> {
                Ok(vec![json!({"id": "language", "value": "zh", "default": "system", "consent": false})])
            }
            fn set(&self, _: &serde_json::Map<String, Value>) -> Result<()> {
                Ok(())
            }
            fn keymap(&self, _: &Value) -> Result<Value> {
                Ok(json!({"keys": {"cut.split": ["cmd+k"]}}))
            }
            fn needs_consent(&self, _: &str) -> bool {
                false
            }
        }
        *app.prefs.write() = Some(Arc::new(Settings));
        app
    }
    /// What is no file and no folder is refused before anything looks into it: every argument that is read or remembered, what is nested, the state of another file.
    #[test]
    fn what_is_no_file_is_not_read() {
        let dir = std::env::temp_dir().join(format!("pn-pipes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("out")).unwrap();
        std::fs::create_dir_all(dir.join("foot")).unwrap();
        std::fs::write(dir.join("out/used.cube"), "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
        let app = app(&dir);
        let pipe = dir.join("a.pipe");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        std::os::unix::fs::symlink(&pipe, dir.join("b.pipe")).unwrap();
        let mut seen = 0;
        for x in PATHS.iter().filter(|x| matches!(x.role, Read | Refer)) {
            let t = find(x.tool).unwrap();
            for op in if x.ops.is_empty() { t.ops } else { x.ops } {
                for f in [pipe.clone(), dir.join("b.pipe"), "/dev/zero".into()] {
                    let mut v = json!(f);
                    for k in x.arg.rsplit('.') {
                        v = json!({k: v})
                    }
                    v["op"] = json!(op);
                    let e = admit(&app, t, &Args::new(v.clone()).unwrap()).expect_err(&format!("{} {v}", x.tool));
                    assert!(e.to_string().contains("not a file"), "{} {v}: {e}", x.tool);
                    seen += 1
                }
            }
        }
        assert!(seen > 300, "{seen}");
        for (tool, v) in [
            ("grade", json!({"op": "trace", "from_seq": format!("timeline:1@{}", pipe.display())})),
            ("media_import", json!({"paths": [dir.join("out"), pipe]})),
            ("place", json!({"sources": [{"media": dir.join("out/used.cube")}, {"media": pipe}]})),
            ("title", json!({"op": "add", "runs": [{"text": "a", "image": pipe}]})),
            ("comp", json!({"op": "set", "comp": "a", "values": {"runs": [{"image": pipe}]}})),
        ] {
            let e = admit(&app, find(tool).unwrap(), &Args::new(v.clone()).unwrap()).expect_err(&format!("{tool} {v}"));
            assert!(e.to_string().contains("not a file"), "{tool} {v}: {e}")
        }
        // files, folders, what is not there and what is no path are none of it
        for v in [json!({"paths": [dir.join("out/used.cube")]}), json!({"paths": [dir.join("out")]}), json!({"paths": [dir.join("nothing.mov")]})] {
            admit(&app, find("media_import").unwrap(), &Args::new(v).unwrap()).unwrap()
        }
        admit(&app, find("media_set").unwrap(), &Args::new(json!({"op": "set", "ids": ["media:1"], "lut": "builtin:warm"})).unwrap()).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// N1 of  generated from the table, so that a new command that writes is tested with the others.
    #[test]
    fn nothing_is_written_over_unasked() {
        crate::doors::with_all(); // what this version holds back is tested as if it were there
        let dir = std::env::temp_dir().join(format!("pn-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["foot", "out", "cards/DCIM/100NZ_F"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        // the project's LUT is one: a LUT is not written without it
        std::fs::write(dir.join("out/used.cube"), "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
        let app = app(&dir);
        let agent = Ctx { actor: "agent:t", ..Ctx::none() };
        // what the recipes name; a template of an earlier run is put aside
        let _ = app.call(&Ctx::none(), "project_template", json!({"op": "remove", "template": "guarded"}));
        for (t, a) in [
            ("render_preset", json!({"op": "save", "name": "guarded", "replace": true})),
            ("project_template", json!({"op": "save", "name": "guarded"})),
            ("project_template", json!({"op": "preset_save", "name": "guarded", "overwrite": true})),
            ("snapshot", json!({"op": "add", "name": "guarded"})),
            ("comp", json!({"op": "create", "name": "guarded"})),
            ("comp", json!({"op": "add", "comp": "guarded", "kind": "color"})),
            ("media_set", json!({"op": "bin_create", "name": "guarded"})),
            ("media_manage", json!({"op": "ingest_save", "name": "guarded", "values": {}, "overwrite": true})),
            ("device", json!({"op": "midi_map", "control": "midi:*/cc/1/16", "command": "play", "profile": "guarded"})),
            ("device", json!({"op": "calibrate", "action": "start", "name": "guarded"})),
            ("device", json!({"op": "calibrate", "action": "read", "xyz": [95.0, 100.0, 108.0]})),
            ("device", json!({"op": "calibrate", "action": "stop"})),
            ("macro", json!({"op": "set", "name": "guarded", "steps": [{"tool": "project_get", "args": {}}]})),
            ("recipe", json!({"op": "save", "recipe": {"recipe": 1, "id": "guarded", "version": "1", "name": {"en": "x", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [], "steps": [{"id": "m", "about": "x", "tool": "project_get", "args": {}}]}})),
        ] {
            app.call(&Ctx::none(), t, a).unwrap_or_else(|e| panic!("{t}: {e:#}"));
        }
        let photo = dir.join("foot/photo.png");
        pn_media::save_image(&photo, &pn_media::Image { w: 32, h: 32, px: vec![[0.5, 0.5, 0.5, 1.0]; 1024], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        let m = app.call(&Ctx::none(), "media_import", json!({"paths": [photo]})).unwrap().json["imported"][0]["id"].clone();
        app.call(&Ctx::none(), "photo", json!({"op": "album", "name": "guarded", "ids": [m]})).unwrap();
        let o = app.call(&Ctx::none(), "comp", json!({"op": "add", "comp": "guarded", "kind": "3d.camera"})).unwrap().json;
        CAMERA.store(o["node"].as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap(), std::sync::atomic::Ordering::Relaxed);
        if !pn_engine::library::shelf().own.iter().any(|o| o.name == "guarded") {
            app.call(&Ctx::none(), "library", json!({"op": "save", "name": "guarded", "type": "fx:gaussian_blur"})).unwrap();
        }
        // an encrypted package of the timeline that can be rendered, and the certificate of a device that plays it
        let j = app.call(&Ctx::none(), "render", json!({"op": "add", "timeline": "plain", "path": dir.join("out/Plain.dcp"), "settings": {"package": "dcp", "encrypt": true, "audio": "pcm24", "audio_channels": "timeline", "rate": "24"}})).unwrap().json;
        let t = std::time::Instant::now();
        loop {
            let r = app.call(&Ctx::none(), "job", json!({"op": "wait", "job": j["job"], "timeout": 5})).unwrap().json;
            match r["state"].as_str() {
                Some("done") => break,
                Some("failed" | "cancelled") => panic!("{r}"),
                _ => assert!(t.elapsed() < std::time::Duration::from_secs(120), "{r}"),
            }
        }
        {
            use pn_base::sys::keys::*;
            let (k, top) = (Key::make(Kind::Rsa).unwrap(), Key::make(Kind::Rsa).unwrap());
            let n = |cn: &str| vec![("CN".to_string(), cn.to_string())];
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
            let c = certificate(&k.public(), &Wanted { of: &n("SM.Room 1"), from: &n("maker"), valid: (now - 5 * 86400, now + 86400 * 400), authority: None, purposes: &[] }, &top).unwrap();
            std::fs::write(dir.join("out/room.pem"), to_pem(&c, "CERTIFICATE")).unwrap();
        }
        app.engine.doc.save(Some(&dir.join("out/film.pounce"))).unwrap();
        let mut n = 0;
        for x in PATHS {
            let Write(exts) = x.role else { continue };
            let ext = if exts.is_empty() { "fcpxml" } else { exts[0] };
            for op in if x.ops.is_empty() { &[""][..] } else { x.ops } {
                // keys of a film only with the person's word, which is given for them here, and again after the other words are taken back
                let keys = (x.tool, *op) == ("deliver", "kdm");
                if keys {
                    app.allow("unlock").unwrap();
                }
                let call = |path: &Path, over: bool| -> Result<Value> {
                    let mut a = recipe(&dir, x.tool, op);
                    if !op.is_empty() {
                        a["op"] = json!(op);
                    }
                    a[x.arg] = json!(path);
                    if over {
                        a["overwrite"] = json!(true);
                    }
                    pn_gpu::autorelease(|| app.call(&agent, x.tool, a)).map(|o| o.json)
                };
                let what = format!("{} {op}", x.tool);
                // what stays, whatever is said: recordings, the project, caches, sources, what lies beside recordings
                let mut kept: Vec<PathBuf> = ["foot/take.mov", "foot/take.lrf", "foot/TAKE.MOV", "out/used.cube", "cards/DCIM/100NZ_F/x.txt"].iter().map(|f| dir.join(f)).collect();
                kept.push(dir.join(format!("foot/beside.{ext}")));
                kept.push(cache_dir().join(format!("x.{ext}")));
                kept.push(support_dir().join(format!("x.{ext}")));
                if x.tool != "project" || matches!(*op, "new" | "close" | "save_copy") {
                    kept.push(dir.join("out/film.pounce"));
                }
                for f in &kept {
                    if !f.exists() {
                        std::fs::write(f, b"precious").unwrap();
                    }
                    let before = hash(f);
                    for over in [false, true] {
                        let e = call(f, over).err().unwrap_or_else(|| panic!("{what} wrote {}", f.display()));
                        let e = format!("{e:#}");
                        assert!(e.contains(&*f.to_string_lossy()), "{what}: the path is named: {e}");
                        assert_eq!(hash(f), before, "{what} {}: {e}", f.display());
                    }
                }
                // a folder, a name that does not fit, a file that is there
                assert!(call(&dir.join("foot"), true).is_err(), "{what}");
                if !exts.is_empty() {
                    let f = dir.join(format!("out/odd-{n}.zzz"));
                    assert!(format!("{:#}", call(&f, true).unwrap_err()).contains("ends in"), "{what}");
                    assert!(!f.exists());
                }
                // (what is written is a project)
                let other = ext == "pounce";
                let f = dir.join(format!("out/there-{n}.{ext}"));
                std::fs::write(&f, b"old").unwrap();
                let e = format!("{:#}", call(&f, false).unwrap_err());
                assert!(e.contains(if other { "another project" } else { "overwrite=true" }) && e.contains(&*f.to_string_lossy()), "{what}: {e}");
                assert_eq!(hash(&f), b"old", "{what}");
                // what this session did not make, only with the word; another project never, whoever allowed it
                assert!(call(&f, true).is_err() && hash(&f) == b"old", "{what}");
                app.allow("replace").unwrap();
                if other {
                    assert!(format!("{:#}", call(&f, true).unwrap_err()).contains("another project") && hash(&f) == b"old", "{what}");
                    std::fs::remove_file(&f).unwrap();
                }
                // with the word: replaced as a whole, nothing else is left behind
                call(&f, true).unwrap_or_else(|e| panic!("{what}: {e:#}"));
                assert_ne!(hash(&f), b"old", "{what}");
                app.rights.lock().clear();
                if keys {
                    app.allow("unlock").unwrap();
                }
                // a new one needs nothing
                let f = dir.join(format!("out/new-{n}.{ext}"));
                call(&f, false).unwrap_or_else(|e| panic!("{what}: {e:#}"));
                app.rights.lock().clear();
                assert!(f.exists(), "{what}");
                let parts = std::fs::read_dir(dir.join("out")).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".part-")).count();
                assert_eq!(parts, 0, "{what}");
                // the project commands moved on to another file: back to the first
                if x.tool == "project" || (x.tool, *op) == ("project_template", "new") {
                    app.engine.doc.open(&dir.join("out/film.pounce")).unwrap();
                }
                n += 1;
            }
        }
        assert!(n >= 29, "{n}");
        // what reads does not write, and none of it runs where it could not be taken back
        for x in PATHS {
            let Write(exts) = x.role else { continue };
            for op in if x.ops.is_empty() { &[""][..] } else { x.ops } {
                let f = dir.join(format!("out/dry.{}", exts.first().unwrap_or(&"fcpxml")));
                let mut a = recipe(&dir, x.tool, op);
                if !op.is_empty() {
                    a["op"] = json!(op);
                }
                a[x.arg] = json!(f);
                for dry in [true, false] {
                    let b = json!({"ops": [{"tool": x.tool, "args": a}], "dry_run": dry});
                    // an export only says what it would write
                    assert!(app.call(&agent, "batch", b).is_err() || dry && x.tool == "interchange", "{} {op} in a batch", x.tool);
                    assert!(!f.exists(), "{} {op}", x.tool);
                }
            }
        }
        assert!(app.call(&agent, "frame_get", json!({"op": "frame", "path": dir.join("out/x.png")})).is_err(), "frame_get only looks");
        // folders: not into what Pounce keeps
        for x in PATHS.iter().filter(|x| x.role == Into && !x.arg.contains('.')) {
            let mut a = json!({x.arg: cache_dir().join("new"), "paths": [dir.join("foot")], "ids": ["media:1"]});
            let t = find(x.tool).unwrap();
            // (further folders, beside one that may be written to)
            if x.arg == "also" {
                (a["also"], a["to"]) = (json!([cache_dir().join("new")]), json!(dir.join("copies")));
            }
            a.as_object_mut().unwrap().retain(|k, _| t.input_schema()["properties"][k.as_str()].is_object());
            if let Some(op) = x.ops.first().or(t.ops.first()) {
                a["op"] = json!(op);
                // (what it does not take)
                if x.tool == "media_manage" {
                    a.as_object_mut().unwrap().remove(if *op == "clone" { "ids" } else { "paths" });
                }
                if matches!(x.tool, "project" | "review") {
                    a.as_object_mut().unwrap().remove("ids");
                }
                if x.tool == "photo" {
                    a.as_object_mut().unwrap().remove(if *op == "ingest" { "ids" } else { "paths" });
                }
                if matches!(x.tool, "vfx" | "interchange") {
                    a.as_object_mut().unwrap().remove("paths");
                }
            }
            let e = format!("{:#}", app.call(&agent, x.tool, a).err().unwrap_or_else(|| panic!("{} wrote into the cache", x.tool)));
            assert!(e.contains("cache"), "{}: {e}", x.tool);
        }
        // what the gate asks about: files that this session did not make, wherever they are
        let ask = |tool: &str, a: Value| rights::needed(&app, tool, &a).len();
        let far = dir.join("far.srt");
        std::fs::write(&far, b"x").unwrap();
        let (near, far) = (dir.join("out/there-4.srt"), far);
        std::fs::write(&near, b"x").unwrap();
        let sub = |f: &Path, over: bool| json!({"op": "export_srt", "path": f, "overwrite": over});
        assert_eq!((ask("subtitle", sub(&far, true)), ask("subtitle", sub(&near, true)), ask("subtitle", sub(&far, false))), (1, 1, 0));
        assert_eq!(ask("command_run", json!({"id": "subtitle", "args": sub(&far, true)})), 1);
        assert_eq!(ask("subtitle", sub(&dir.join("foot/take.mov"), true)), 0, "never, whoever says so");
        assert_eq!(ask("render", json!({"op": "add", "path": far, "overwrite": true})), 1);
        for f in [cache_dir(), support_dir()] {
            for e in std::fs::read_dir(f).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("x.")) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        drop(app);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// A job of photos of the render queue writes into the folder that `path` names, as photo op=export does into its folder: that folder is asked
    /// about, not the one that it lies in, and what it may replace are the pictures of its kind there, not the folder.
    #[test]
    fn a_job_of_photos_is_asked_about_as_its_folder_and_its_pictures() {
        let dir = std::env::temp_dir().join(format!("pn-files-photos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // (beside the folder of the project, which an agent is given)
        let shots = dir.join("shots");
        for d in [&shots, &dir.join("p/out")] {
            std::fs::create_dir_all(d).unwrap();
        }
        for f in ["a.jpg", "b.png", "c.heic", "d.tif"] {
            std::fs::write(shots.join(f), b"x").unwrap();
        }
        let app = app(&dir.join("p"));
        // (what Cargo starts is given the temporary folder: as the application, which is not)
        app.with_cargo.store(false, std::sync::atomic::Ordering::Relaxed);
        let job = |values: Value| json!({"op": "add", "photos": ["clip:2"], "path": shots, "values": values});
        assert_eq!(elsewhere(&app, "render", &job(json!({}))), [shots.clone()], "the folder that they go into");
        assert_eq!(replaces(&app, "render", &job(json!({}))), Vec::<PathBuf>::new());
        assert_eq!(replaces(&app, "render", &job(json!({"overwrite": true}))), [shots.join("a.jpg")]);
        assert_eq!(replaces(&app, "render", &job(json!({"overwrite": true, "format": "heic"}))), [shots.join("c.heic")]);
        let mut print = job(json!({}));
        (print["overwrite"], print["preset"]) = (json!(true), json!("print"));
        assert_eq!(replaces(&app, "render", &print), [shots.join("d.tif")], "the format of its preset");
        // (a film's path is its file: the folder that it lies in is asked about)
        assert_eq!(elsewhere(&app, "render", &json!({"op": "add", "path": shots.join("a.mov")})), [shots.clone()]);
        drop(app);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// Proxies go where the project says: in a folder of the person's, files of their names are files like others.
    #[test]
    fn proxies_replace_nothing_unasked() {
        let dir = std::env::temp_dir().join(format!("pn-files-p-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["foot", "out", "px"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("foot/take.mov"), b"take").unwrap();
        let app = app(&dir);
        let place = |d: &str| _ = app.call(&Ctx::none(), "media_location", json!({"op": "set", "values": {"proxies": dir.join(d)}})).unwrap();
        let make = |over: bool| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "media_proxy", json!({"op": "generate", "ids": ["media:1"], "overwrite": over})).map(|o| o.json);
        let file = || pn_engine::proxies::target(&app.project(), &app.project().media[&1], 1080).unwrap();
        place("px");
        assert_eq!(file().parent(), Some(&*dir.join("px")));
        std::fs::write(file(), b"mine").unwrap();
        let e = format!("{:#}", make(false).unwrap_err());
        assert!(e.contains("overwrite=true") && e.contains(&*file().to_string_lossy()), "{e}");
        // beside recordings, and where another file of the project is: not even with the word
        place("foot");
        std::fs::write(file(), b"mine").unwrap();
        let e = format!("{:#}", make(true).unwrap_err());
        assert!(e.contains("did not make it"), "{e}");
        assert_eq!(hash(&file()), b"mine");
        place("px");
        let used = file();
        app.mutate(&Args::new(json!({})).unwrap(), "Proxy", |p| Ok(p.media_mut(1)?.proxy_path = used.to_string_lossy().into())).unwrap();
        let e = format!("{:#}", make(true).unwrap_err());
        assert!(e.contains("the proxy of media of this project"), "{e}");
        assert_eq!(hash(&used), b"mine");
        drop(app);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// A path that an operation has no use for is not written to either: `close` took one, and no rule knew of it.
    #[test]
    fn operations_without_a_role_do_not_touch_the_path() {
        let dir = std::env::temp_dir().join(format!("pn-files-o-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["foot", "out"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let (mut n, agent) = (0, Ctx { actor: "agent:t", ..Ctx::none() });
        let mut args: Vec<(&str, &str)> = PATHS.iter().filter(|x| matches!(x.role, Write(_) | Into) && !x.arg.contains('.')).map(|x| (x.tool, x.arg)).collect();
        args.sort();
        args.dedup();
        for (tool, arg) in args {
            let t = find(tool).unwrap();
            let known: Vec<&str> = PATHS.iter().filter(|x| x.tool == tool && x.arg == arg).flat_map(|x| x.ops.iter().copied()).collect();
            if known.is_empty() {
                continue;
            }
            for op in t.ops.iter().filter(|o| !known.contains(o)) {
                let app = app(&dir);
                let (new, there) = (dir.join(format!("out/new-{n}.pounce")), dir.join(format!("out/there-{n}.srt")));
                std::fs::write(&there, b"old").unwrap();
                for f in [&new, &there] {
                    let a = json!({"op": op, arg: f, "overwrite": true, "clip": "clip:2", "clips": ["clip:2"], "ids": ["media:1"], "values": {}, "text": "x", "at": "0s"});
                    let mut a = a;
                    a.as_object_mut().unwrap().retain(|k, _| t.input_schema()["properties"][k.as_str()].is_object());
                    let _ = pn_gpu::autorelease(|| app.call(&agent, tool, a));
                }
                assert!(!new.exists() && hash(&there) == b"old", "{tool} op={op} wrote to {arg}: give it a role in PATHS");
                n += 1;
            }
        }
        assert!(n > 30, "{n}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// Stills are named when they are made, so no table knows their files: all of them are asked about before the first is written, by the same
    /// rule, and a call that is refused leaves nothing behind.
    #[test]
    fn stills_are_files_like_others() {
        let dir = std::env::temp_dir().join(format!("pn-files-s-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["foot", "out", "far"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("foot/take.mov"), b"take").unwrap();
        let app = app(&dir);
        let agent = Ctx { actor: "agent:t", ..Ctx::none() };
        // two pictures: plain_0.png and plain_1.png
        let args = |folder: &str, over: bool| json!({"op": "times", "timeline": "plain", "at": ["0f", "1f"], "folder": dir.join(folder), "name": "{timeline}_{frame}", "overwrite": over});
        let call = |a: Value| pn_gpu::autorelease(|| app.call(&agent, "still_export", a)).map(|o| o.json);
        let list = |d: &str| {
            let mut v: Vec<String> = std::fs::read_dir(dir.join(d)).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
            v.sort();
            v
        };
        // one of them is there: neither is written, the other name is not taken
        std::fs::write(dir.join("out/plain_1.png"), b"old").unwrap();
        let before = list("out");
        let e = format!("{:#}", call(args("out", false)).unwrap_err());
        assert!(e.contains("1 of 2 files exist") && e.contains("plain_1.png") && e.contains("overwrite=true"), "{e}");
        assert_eq!((list("out"), hash(&dir.join("out/plain_1.png"))), (before, b"old".to_vec()));
        // with the word a person is asked; without one nothing is done
        let before = list("out");
        let e = format!("{:#}", call(args("out", true)).unwrap_err());
        assert!(e.contains("--allow replace") && (list("out"), hash(&dir.join("out/plain_1.png"))) == (before, b"old".to_vec()), "{e}");
        app.allow("replace").unwrap();
        // then both are whole and nothing else is left
        call(args("out", true)).unwrap();
        assert!(hash(&dir.join("out/plain_1.png")) != b"old" && list("out").iter().all(|f| !f.contains(".part-")), "{:?}", list("out"));
        // beside recordings: new names are free, what Pounce did not make stays, also with the word, and then not one of the others is written
        std::fs::write(dir.join("foot/plain_1.png"), b"mine").unwrap();
        let e = format!("{:#}", call(args("foot", true)).unwrap_err());
        assert!(e.contains("plain_1.png") && e.contains("did not make it"), "{e}");
        assert_eq!((list("foot"), hash(&dir.join("foot/plain_1.png"))), (vec!["plain_1.png".to_string(), "take.mov".to_string()], b"mine".to_vec()));
        std::fs::remove_file(dir.join("foot/plain_1.png")).unwrap();
        call(args("foot", false)).unwrap();
        // its own are replaced there
        call(args("foot", true)).unwrap();
        assert_eq!(hash(&dir.join("foot/take.mov")), b"take");
        // a picture that the project shows is a source
        let used = dir.join("far/plain_0.png");
        std::fs::write(&used, b"used").unwrap();
        app.mutate(&Args::new(json!({})).unwrap(), "Media", |p| {
            p.media.insert(50, Arc::new(MediaItem { id: 50, name: "plain_0.png".into(), path: used.to_string_lossy().into(), ..Default::default() }));
            Ok(())
        })
        .unwrap();
        let e = format!("{:#}", call(args("far", true)).unwrap_err());
        assert!(e.contains("media of this project"), "{e}");
        assert_eq!((list("far"), hash(&used)), (vec!["plain_0.png".to_string()], b"used".to_vec()));
        // not into what Pounce keeps, not into another application's
        for d in [cache_dir().join("stills"), support_dir().join("stills")] {
            let a = json!({"op": "times", "timeline": "plain", "at": ["0f"], "folder": d, "overwrite": true});
            let seen = || std::fs::read_dir(&d).map(|r| r.flatten().map(|e| e.file_name()).collect::<HashSet<_>>()).ok();
            let before = seen();
            assert!(call(a).is_err() && seen() == before, "{}", d.display());
        }
        assert!(format!("{:#}", call(args("out/Film.app/in", true)).unwrap_err()).contains("another application"));
        // what is refused for another reason leaves no folder behind
        for (k, v) in [("quality", json!(7)), ("size", json!([0, 9])), ("at", json!(["900f"])), ("name", json!("{nonsense}"))] {
            let mut a = args("made", false);
            a[k] = v;
            assert!(call(a).is_err(), "{k}");
            assert!(!dir.join("made").exists(), "{k}: an empty folder was left behind");
        }
        // what the person is asked about: files that this session did not make, only with the word, never for a plan
        std::fs::create_dir(dir.join("other")).unwrap();
        std::fs::write(dir.join("other/plain_1.png"), b"x").unwrap();
        let ask = |a: Value| replaces(&app, "still_export", &a).len();
        let mut plan = args("other", true);
        plan["op"] = json!("plan");
        assert_eq!((ask(args("other", true)), ask(args("other", false)), ask(args("out", true)), ask(plan)), (1, 0, 0, 0));
        assert_eq!(rights::needed(&app, "batch", &json!({"ops": [{"tool": "still_export", "args": args("other", true)}]})).len(), 1);
        drop(app);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// A render asks the same rule: nothing over recordings, not even when they lie beside each other.
    #[test]
    fn renders_keep_away_from_recordings() {
        let dir = std::env::temp_dir().join(format!("pn-files-r-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["foot", "out"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in ["foot/take.mov", "foot/take.lrf", "foot/other.wav", "out/mix.wav"] {
            std::fs::write(dir.join(f), f).unwrap();
        }
        let app = app(&dir);
        let add = |f: &str| {
            let a = json!({"op": "add", "start": false, "path": dir.join(f), "overwrite": true, "settings": {"kind": "audio_only", "audio": "pcm24"}});
            app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "render", a).map(|o| o.json)
        };
        let e = format!("{:#}", add("foot/other.wav").unwrap_err());
        assert!(e.contains("take.mov") && e.contains("did not make it"), "{e}");
        assert!(format!("{:#}", add("out/mix.wav").unwrap_err()).contains("--allow replace") && add("foot/new.wav").is_ok());
        app.allow("replace").unwrap();
        assert!(add("out/mix.wav").is_ok());
        assert!(format!("{:#}", add("out/Film.app/x.wav").unwrap_err()).contains("another application"));
        // a job that names its place by parameters is stopped when it starts
        app.call(&Ctx::none(), "render", json!({"op": "set", "job": "job:0", "preset": "wav", "values": {"location": dir.join("foot"), "file_name": "other"}})).unwrap();
        let j = app.call(&Ctx::none(), "render", json!({"op": "add", "start": false, "preset": "wav"})).unwrap().json;
        app.call(&Ctx::none(), "render", json!({"op": "set", "job": j["job"], "values": {"file_name": "other"}})).unwrap();
        let e = format!("{:#}", app.call(&Ctx::none(), "render", json!({"op": "start", "job": j["job"], "overwrite": true})).err().unwrap());
        assert!(e.contains("did not make it"), "{e}");
        assert_eq!(hash(&dir.join("foot/other.wav")), b"foot/other.wav");
        drop(app);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
