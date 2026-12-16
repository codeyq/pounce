//! What a connected program may do at all (mcp-permissions): scopes of each client (read, edit, render, files, delete), and the folders that its calls may
//! name. Both are the person's: settings of this Mac (`agent_scopes`, `agent_folders`), or given with the start of a session without a window. Nothing that
//! is set here gives a right that is asked about (`rights`): it only takes away. A person, in the window or at the terminal, is not limited.
use crate::*;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// Look: the project, media, pictures, numbers.
    Read,
    /// Change the project, what undo takes back.
    Edit,
    /// Make films, proxies and copies, which takes the machine for a while.
    Render,
    /// Write files, or move them.
    Files,
    /// Take something away: clips, media, files, things of the library.
    Delete,
}
use Scope::*;
pub const ALL: [Scope; 5] = [Read, Edit, Render, Files, Delete];
impl Scope {
    pub fn id(self) -> &'static str {
        ["read", "edit", "render", "files", "delete"][self as usize]
    }
}
/// What is set. Empty: no limit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limits {
    by: Vec<(String, BTreeSet<Scope>)>,
    folders: Vec<PathBuf>,
}
impl Limits {
    /// `scopes`: one program in a line, "cursor: read, edit" (by its name; * every other one; without a name everybody; all, none). Also one after the other with
    /// a ; between them, as they are typed (`entries`). `folders`: one in a line.
    pub fn parse(scopes: &str, folders: &str) -> Result<Limits> {
        let mut by: Vec<(String, BTreeSet<Scope>)> = vec![];
        for part in entries(scopes) {
            let (who, what) = part.split_once(':').unwrap_or(("*", &part));
            let mut set = BTreeSet::new();
            for w in words(what) {
                match w {
                    "all" => set.extend(ALL),
                    "none" => {}
                    w => _ = set.insert(ALL.into_iter().find(|s| s.id() == w).with_context(|| format!("'{w}' is not a scope; there are {}, all and none", ALL.map(Scope::id).join(", ")))?),
                }
            }
            ensure!(!what.trim().is_empty(), "'{part}' names no scope; none says that a program may do nothing");
            // (exactly as Pounce names it: `doors::written_name`)
            by.push((crate::doors::written_name(who), set));
        }
        let mut dirs = vec![];
        for f in folders.split(['\n', ';']).map(str::trim).filter(|f| !f.is_empty()) {
            ensure!(f.starts_with('/') || f.starts_with('~'), "'{f}' is not a folder from its root (/Volumes/Work)");
            dirs.push(pn_model::guard::plain(Path::new(f)));
        }
        Ok(Limits { by, folders: dirs })
    }
    pub fn is_empty(&self) -> bool {
        self.by.is_empty() && self.folders.is_empty()
    }
    /// The scopes of a client; None: every one.
    pub fn of(&self, client: &str) -> Option<&BTreeSet<Scope>> {
        let c = crate::doors::written_name(client);
        let hit = |n: &str| self.by.iter().find(|b| b.0 == n).map(|b| &b.1);
        hit(&c).or_else(|| hit("*"))
    }
    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }
    /// Both, as tight as the tighter one.
    fn with(&self, o: &Limits, client: &str) -> (Option<BTreeSet<Scope>>, Vec<PathBuf>) {
        let s = match (self.of(client), o.of(client)) {
            (Some(a), Some(b)) => Some(a.intersection(b).copied().collect()),
            (a, b) => a.or(b).cloned(),
        };
        // a folder counts when both know it
        let inside = |f: &PathBuf, l: &[PathBuf]| l.is_empty() || l.iter().any(|d| f.starts_with(d));
        let mut f: Vec<PathBuf> = self.folders.iter().filter(|f| inside(f, &o.folders)).chain(o.folders.iter().filter(|f| inside(f, &self.folders))).cloned().collect();
        f.sort();
        f.dedup();
        (s, f)
    }
}
fn words(what: &str) -> impl Iterator<Item = &str> {
    what.split([',', ' ']).map(str::trim).filter(|w| !w.is_empty())
}
/// What is said of each program, one by one. A ; ends what is said of one only where that is whole (its name, and scopes): the name of a panel may have one in it.
fn entries(text: &str) -> Vec<String> {
    let scope = |w: &str| matches!(w, "all" | "none") || ALL.iter().any(|s| s.id() == w);
    let whole = |p: &str| words(p.split_once(':').map_or(p, |x| x.1)).all(scope) && words(p.split_once(':').map_or(p, |x| x.1)).next().is_some();
    let mut out = vec![];
    for line in text.split('\n') {
        let mut at: Option<usize> = None;
        let mut from = 0;
        for (i, _) in line.match_indices(';').chain([(line.len(), "")]) {
            let part = line[from..i].trim();
            if part.is_empty() || whole(part) {
                out.extend((!part.is_empty()).then(|| part.to_string()));
                (from, at) = (i + 1, None)
            } else {
                at.get_or_insert(i);
            }
        }
        // (what is not whole is said as it is, up to its first ;)
        if let Some(i) = at {
            out.push(line[from..i].trim().to_string());
            out.extend(entries(line.get(i + 1..).unwrap_or("")))
        }
    }
    out
}
/// The setting as it is kept: one program in a line, so that no name is cut out of a text again. None: it is so already.
pub fn in_lines(text: &str) -> Option<String> {
    let t = entries(text).join("\n");
    (t != text).then_some(t)
}
/// Words of operations that take something away.
const AWAY: &[&str] = &["delete", "remove", "trash", "clear", "forget", "unregister", "empty", "lift", "extract", "cut"];
pub(crate) fn takes_away(tool: &str, op: &str) -> bool {
    // (to cut to another angle, and the cuts of a list, take nothing away)
    let word = |w: &str| AWAY.contains(&w) && (w != "cut" || matches!(tool, "edit" | "gap"));
    op.split('_').any(word) && !matches!((tool, op), ("media_manage", "extract_audio") | ("grade_node", "extract") | ("privacy", _))
}
/// Operations of tools that change something, and only look.
const LOOKS: &[&str] = &[
    "get", "list", "info", "status", "state", "presets", "preset", "spaces", "cameras", "rows", "columns", "events", "markers", "find", "contents", "verify", "plan", "report", "check", "compare", "log", "lists", "formats", "validate",
    "versions", "recent", "suggest", "search", "show", "unused", "duplicates", "fonts", "animations", "topics", "library_list", "library_check", "preset_list", "template_list", "saved", "volumes", "luts", "cdl", "styles", "unmatched",
    "help", "facts", "missing", "measure", "loudness", "expand", "source", "uses", "elsewhere", "takes", "prompt", "devices", "missing_fonts", "ingest_presets", "spectrum", "spectrogram", "phase", "layers", "silence", "state_of", "tasks", "score", "review", "changes", "judge", "scan", "visual",
];
fn reads(tool: &str, op: &str) -> bool {
    match (tool, op) {
        // they change what this session does, not the project
        ("playback" | "help", _) => op != "write",
        // (and not what others have: their work that goes on, the film that they share, what is kept for them)
        ("collab", "follow") | ("audio_monitor", "speakers") => true,
        _ => LOOKS.contains(&op),
    }
}
pub(crate) fn renders(tool: &str, op: &str, a: &Value) -> bool {
    match (tool, op) {
        ("render", "add" | "patch") => a["start"] != false,
        ("render", "live") => true,
        ("render", "start" | "resume")
        | ("render_in_place", "start")
        | ("media_proxy", "generate" | "optimize" | "watch" | "auto")
        | ("media_transcode", "start")
        | ("media_manage", "transcode" | "extract_audio")
        | ("variant", "render")
        | ("audio_process", "bounce" | "separate")
        | ("cache", "render" | "keep") => true,
        _ => false,
    }
}
/// The scopes that a call needs, with what needs them; whatever it is wrapped in.
pub fn needed(app: &App, tool: &str, args: &Value) -> BTreeMap<Scope, String> {
    let mut out = BTreeMap::new();
    let Some(t) = find(tool) else { return out };
    let Some(a) = rights::as_read(tool, args) else { return out };
    let op = a["op"].as_str().unwrap_or("");
    let what = if op.is_empty() { tool.to_string() } else { format!("{tool} op={op}") };
    let mut put = |s: Scope| _ = out.entry(s).or_insert_with(|| what.clone());
    match (tool, op) {
        // a command of the interface can be any of them
        ("command_run", _) if a["id"].as_str().is_some_and(|i| find(i).is_none()) => ALL.into_iter().for_each(put),
        ("command_run", _) => return needed(app, a["id"].as_str().unwrap_or(""), &a["args"]),
        ("batch", _) => {
            for o in a["ops"].as_array().into_iter().flatten() {
                needed(app, o["tool"].as_str().unwrap_or(""), &o["args"]).into_iter().for_each(|(s, w)| _ = out.entry(s).or_insert(w))
            }
        }
        ("macro", "run") => {
            for (t, a) in tools::macro_steps(&a) {
                needed(app, &t, &a).into_iter().for_each(|(s, w)| _ = out.entry(s).or_insert(w))
            }
        }
        // a script of Python can do whatever its person can; one of JavaScript has the commands alone, each a call of its own
        ("script", "run") if a["dry_run"] != true && !tools::script::commands_alone(&a) => ALL.into_iter().for_each(put),
        ("script", "run") => put(Read),
        ("script", "intent") => {
            if let Ok((t, a)) = scripts::intents::find(a["name"].as_str().unwrap_or("")).and_then(|i| i.call(&a["args"].as_object().cloned().unwrap_or_default())) {
                needed(app, t, &a).into_iter().for_each(|(s, w)| _ = out.entry(s).or_insert(w))
            }
        }
        // (a file of its own, also when it is only tried)
        ("script", "client") => [Edit, Files].into_iter().for_each(put),
        ("script", "examples" | "intents" | "stop") | ("device", "discover" | "learn" | "console") | ("capture", "tape_out") => put(Read),
        // what the steps of a workflow are is seen when they run: each is a call of its own
        ("ui_control", "state" | "menu") => put(Read),
        // the hand of an agent in the window can do whatever a person can
        ("ui_control", "command" | "act" | "script" | "gesture") => ALL.into_iter().for_each(put),
        ("ui_control", _) => put(Read),
        _ if t.read_only => put(Read),
        _ => {
            let dry = a["dry_run"] == true;
            let files = files::writes(app, tool, &a);
            let reads = !files && reads(tool, op);
            if reads || dry {
                put(Read)
            } else {
                if !files || !matches!(tool, "frame_save" | "report" | "interchange" | "diagnostics" | "light_report") && (tool, op) != ("deliver", "upload") {
                    put(Edit)
                }
                if files || rights::moves(tool, op) {
                    put(Files)
                }
                if renders(tool, op, &a) {
                    put(Render)
                }
                // (a difference can be any change)
                if takes_away(tool, op) || (tool, op) == ("diff", "apply") {
                    put(Delete)
                }
            }
        }
    }
    out
}
/// What came from elsewhere, and nobody knows from whom, may do: as little as the least of those who could have left it.
const LEAST: [Scope; 2] = [Read, Edit];
const NOBODY: &str = "Nobody knows who has made this (of before 0.4, or by somebody who was removed since), and such a thing looks at the project and edits it, no more. The person makes it theirs once they have read it: macro(op=set, name, steps), script(op=save), recipe(op=save) with what is in it. Nothing was done";
/// It was not done because nobody knows who has made what runs.
pub fn nobody_knows(e: &str) -> bool {
    e.contains("Nobody knows who has made this")
}
/// Who decides about limits.
const WHOSE: &str = "The person decides about that (Settings > Agent; without a window pounce mcp --scopes and --folders). Nothing was done";
const GUEST: &str = "A device of another machine sees what belongs to the project, unless it was paired to write files (Settings > Remote agents). Nothing was done";
const GUEST_PANEL: &str = "A panel that was not given files sees what belongs to the project. Nothing was done";
/// Why an agent sees what belongs to the project and nothing else of this Mac: a device of another machine that was not given files, a panel that was not, what nobody knows
/// who has made it. None: it is no guest.
fn guest(app: &App, client: &str) -> Option<&'static str> {
    if crate::remote::limit(app, client).is_some_and(|s| !s.contains(&Files)) || crate::doors::is_unknown(client) {
        return Some(GUEST);
    }
    crate::panels::permit(client).filter(|p| p.guest()).map(|_| GUEST_PANEL)
}
/// What an agent may do because of what it is: of a device of another machine what it was paired for, of a panel what the person has agreed to.
fn given(app: &App, client: &str) -> Option<BTreeSet<Scope>> {
    crate::remote::limit(app, client).or_else(|| crate::panels::permit(client).map(|p| p.scopes))
}
/// What a device of another machine that was not given files (a guest) may know and do: tools, and their operations, that tell of the open project and change it.
/// **Everything else is refused**, whatever it is called, a command that is added too: until somebody has thought about it and put it here. What a call needs
/// besides (`needed`) and which files it may name (`fence`) is asked for as of every agent. Not here: the person's other projects, settings, hooks, devices and
/// pairings; what they keep for every project (looks, presets, templates, LUTs, sounds, fonts, voices, networks, keywords, macros); the disks, the cache, the work and
/// the parts of this Mac; what agents were told. (What such a device makes itself, a macro or a script, it may make; it is held to what it may do when it runs.)
pub const GUESTS: &[(&str, &str)] = &[
    // the project
    ("app_info", ""),
    ("schema_get", ""),
    ("help", "topics get search"),
    ("project_get", ""),
    ("project", "validate versions save autosave revert restore"),
    ("project_settings", "get set"),
    ("project_check", "report repair"),
    ("history", "list undo redo jump revert"),
    ("snapshot", "add list restore compare set remove"),
    ("timeline_backup", "keep list restore"),
    ("diff", "compare apply"),
    ("collab", "list changes follow lease release lock unlock refresh say"),
    ("review", "add reply resolve set remove list to_markers from_markers"),
    ("variables", "list expand set rename titles fields"),
    // timelines
    ("timeline", "create from_media activate rename duplicate delete set_range clear_range settings cleanup merge guides"),
    ("timeline_get", ""),
    ("timeline_index", "events markers find"),
    ("timeline_compare", ""),
    ("timeline_build", "media handles"),
    ("select", ""),
    ("place", ""),
    ("edit", "split delete ripple_delete lift extract move copy duplicate paste cut join enable disable link unlink rename label close_gap close_all_gaps insert_gap swap freeze nudge paste_attributes remove_attributes set split_layers align_frame distribute_frame connect"),
    ("trim", "resize ripple roll slip slide to_playhead extend set_source dynamic"),
    ("track", "add remove move set duplicate target folder"),
    ("marker", "add set remove list next prev chapters annotate"),
    ("speed", "set fit ramp points curve stretch smooth freeze reset quality beats"),
    ("compound", "create decompose multicam switch split"),
    ("multicam", "create auto_group info set add_angle remove_angle resync switch auto_switch audio grade flatten join split_gaps from_timeline originals use_originals"),
    ("gap", "list trim set close fill copy cut paste"),
    ("duration", "set get"),
    ("fade", "set batch to_playhead clear get"),
    ("flag", "add remove set clear list"),
    ("nudge", "clips cuts sound frames"),
    ("pan_zoom", "set swap clear get punch"),
    ("crop", "set aspect reset get"),
    ("match_frame", "source timeline elsewhere uses"),
    ("replace", "clip media"),
    ("take", "add select next previous rate remove finalise list"),
    ("transition", "set add toggle replace copy remove find check add_all"),
    ("variant", "create list update detach"),
    ("cover", "find make"),
    ("assemble", "shots music montage rough_cut highlights plan apply judge"),
    ("report", "lists"),
    // media
    ("media_get", ""),
    ("media_import", ""),
    ("media_browse", "list info"),
    ("media_set", "set mark transform trash restore trash_empty remove duplicate order bin_create bin_set bin_rename bin_remove bin_move bin_auto"),
    ("media_relink", "list"),
    ("media_usage", "list unused duplicates remove unite"),
    ("media_subclip", "create set lift"),
    ("media_sync", "find attach nudge detach list align angles"),
    ("media_table", "columns rows set fields define undefine"),
    ("media_text", "list cues subtitles markers"),
    ("media_analyze", "scene_cuts shots split_at_cuts subclips quality best_frames shot_type faces ocr slate objects look takes reframe palette sound ltc"),
    ("media_search", ""),
    ("media_proxy", "status"),
    ("media_transcode", "status"),
    ("keywords", "apply rate"),
    ("conform", "report lock conflicts compare"),
    ("vfx", "name list"),
    ("interchange", "formats"),
    ("photo", "album list get group auto tone point edit mask repair tag paste reset duplicate merge denoise enlarge sharpest join leave proof history go_back export_look locate"),
    // pictures
    ("param_get", ""),
    ("param_set", ""),
    ("keyframe", "add remove clear list move ease loop smooth edit scale reverse sheet separate join auto record policy expression modifier measure"),
    ("link", "help list check set remove"),
    ("fx", "add remove enable disable reorder move copy reset list clear pip collage measure sample stamp dead_pixels repair"),
    ("title", "add set get style ruby replace check fit animations watermark burnin from_csv from_clips data data_update data_release slots override words introduce"),
    ("subtitle", "add add_many set list style clear split merge shift snap words clip_style pair unpair link unlink convert check fix spell language replace"),
    ("transcript", "get set search speaker delete move place fillers pauses assemble align_script"),
    ("generator", "list add flight"),
    ("mask", "object wipe paint paint_clear make list remove add set delete place get"),
    ("motion_track", "run point planar clear features frame_mode node attach surface camera"),
    ("stabilize", "analyze set remove get reframe dolly"),
    ("lens", "analyze apply"),
    ("privacy", "find apply check list remove"),
    ("immersive", "view viewer reframe turn place off stereo align pair patch get"),
    ("comp", "kinds list get create effect unique reset delete add write remove connect disconnect insert set move group ungroup publish unpublish copy paste duplicate shape_add shape_set shape_remove curve publish_set annotate instance independent version_add version_choose version_remove cache check passes crypto pick calibrate variants"),
    ("color_manage", "get set input input_lut rule_set rule_remove cameras ocio trim hdr10plus hdrvivid"),
    ("lut", "apply look clear missing"),
    ("grade", "get set_curve copy apply reset enable disable look cdl_set auto warp pick ripple pick_white pick_grey pick_black match chart pipeline trace before_after"),
    ("grade_node", "add remove connect disconnect insert extract swap set move copy paste duplicate copy_to swap_channels window_add window_set window_remove window_duplicate window_convert share unlink lock rename uses matte alpha_out compound decompose layer"),
    ("grade_version", "add list select remove rename move share unshare default"),
    ("grade_group", "add remove list rename grade split collapse"),
    ("still", "grab list apply remove set"),
    ("sizing", "get reset"),
    ("frame_get", "frame grid before_after contact_sheet media clip pixel"),
    ("frame_compare", ""),
    ("frame_sheet", "compare lightbox"),
    ("scope_read", ""),
    ("qc", "visual scan flash verify pace spelling"),
    ("playback", "range around again loop bypass scrub stop state get set check checked draw_again"),
    // sound
    ("audio_measure", "loudness clips spectrum spectrogram phase silence picture excerpt state"),
    ("audio_process", "normalize remove_silence bounce type_preset auto_mix fit_music beats learn_noise renew checkerboard match zero_crossing repair_samples field_mix separate"),
    ("audio_bus", "list add remove set move route send send_remove group group_remove coalesce link unlink objects"),
    ("audio_automation", "list mode write draw clear follow"),
    // films
    ("render", "add patch set start pause resume cancel remove move duplicate check validate clear live"),
    ("render_in_place", "start status revert"),
    ("job", "get wait"),
    ("deliver", "credentials"),
    // what it makes itself
    ("macro", "record stop cancel set run rename remove"),
    ("script", "run save stop examples intents intent"),
    ("recipe", "save start next stop"),
    ("device", "osc_map midi_map hid_map"),
];
/// Of tools without operations: what they tell that a guest may know, by this argument.
const GUESTS_ASK: &[(&str, &str, &[&str])] = &[
    ("app_info", "topic", &["overview", "server", "workflow", "time", "selectors"]),
    ("schema_get", "kind", &["tools", "tool", "coverage", "params", "effect", "effects", "transition", "transitions", "generator", "generators", "errors"]),
];
/// What of a call a guest may not know or do (`GUESTS`), whatever it is wrapped in: its name. None: it may.
pub(crate) fn not_for_guests(tool: &str, args: &Value) -> Option<String> {
    let name = |op: &str| if op.is_empty() { tool.to_string() } else { format!("{tool} op={op}") };
    let inside = |t: &Value, a: &Value| not_for_guests(t.as_str().unwrap_or(""), a);
    match tool {
        // (a command of the interface is none of theirs)
        "command_run" => return if args["id"].as_str().is_some_and(|i| find(i).is_some()) { inside(&args["id"], &args["args"]) } else { Some(name("")) },
        "batch" => return args["ops"].as_array().into_iter().flatten().find_map(|o| inside(&o["tool"], &o["args"])),
        _ => {}
    }
    // (as the call is read; one that cannot be read is judged as it stands)
    let a = rights::as_read(tool, args).unwrap_or_else(|| args.clone());
    let op = a["op"].as_str().unwrap_or("");
    let may = GUESTS.iter().any(|(t, ops)| *t == tool && if ops.is_empty() { find(tool).is_some_and(|t| t.ops.is_empty()) } else { ops.split(' ').any(|o| o == op) });
    let asks = GUESTS_ASK.iter().find(|x| x.0 == tool).is_none_or(|(_, k, may)| a[*k].as_str().is_none_or(|v| may.contains(&v)));
    (!may || !asks).then(|| name(op))
}
/// Where the project lies, and its media.
fn of_project(p: &Project) -> Vec<PathBuf> {
    let dir = |f: &str| Path::new(f).parent().filter(|d| d.is_absolute() && d.parent().is_some()).map(pn_model::guard::plain);
    let all: BTreeSet<PathBuf> = p.media.values().filter_map(|m| dir(&m.path)).chain(dir(&p.path)).collect();
    all.into_iter().collect()
}
/// What a panel that sees the project sees: what the person agreed to is the project, one by one. Its file, every file and folder that it reads (its
/// recordings and their proxies, LUTs, pictures, tables, packages: `places`) and the folders that it works in (`Project::folders`). What only lies beside
/// them is none of it: a recording from Downloads does not bring Downloads along, nor a film among the Documents the Documents, nor the folder that a film
/// of its queue goes to (the Desktop) what lies there.
fn files_of_project(p: &Project) -> Vec<PathBuf> {
    use pn_model::places::{self, Place};
    // (a name without a folder is one of a library of this Mac, which is no place of the project)
    let at = |s: &str| s.starts_with(['/', '~']).then(|| abs_path(s));
    let named = places::list(p).into_keys().filter(|(k, _)| *k != Place::Render).filter_map(|(_, s)| at(&s));
    let works_in = [&p.folders.media, &p.folders.proxies, &p.folders.stills, &p.folders.renders, &p.folders.cache].into_iter().chain(&p.folders.shots).filter_map(|f| places::folder(p, f));
    let all: BTreeSet<PathBuf> = named.chain(works_in).chain(at(&p.path)).filter(|f| f.parent().is_some()).collect();
    all.into_iter().collect()
}
/// The fence of a panel that sees the project (`files_of_project`, as tight as `folders` of the person), made once for each state of the project: every
/// name in it is looked up on the disk.
fn of_panel(p: &ProjectRef, folders: Vec<PathBuf>, own: &[PathBuf]) -> Arc<pn_model::fence::Fence> {
    type Kept = (std::sync::Weak<Project>, Vec<PathBuf>, Vec<PathBuf>, Arc<pn_model::fence::Fence>);
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
    if let Some(k) = KEPT.lock().as_ref().filter(|k| std::ptr::eq(k.0.as_ptr(), Arc::as_ptr(p)) && k.1 == folders && k.2 == own) {
        return k.3.clone();
    }
    let of = |folders| Limits { by: vec![], folders };
    let f = Arc::new(pn_model::fence::Fence::new(&of(folders.clone()).with(&of(files_of_project(p)), "").1, own, GUEST_PANEL));
    *KEPT.lock() = Some((Arc::downgrade(p), folders, own.to_vec(), f.clone()));
    f
}
/// The folders that whoever calls is held to (`pn_model::fence`): a call says nothing outside of them, and nothing outside of them comes into the project.
pub(crate) fn fence(app: &App, actor: &str) -> Option<Arc<pn_model::fence::Fence>> {
    let client = actor.strip_prefix("agent:")?;
    let (set, session) = (app.limits.read().clone(), app.session_limits.read().clone());
    // a device of another machine that was not given files sees what belongs to the project, and nothing else of this Mac
    // (so does what nobody knows who has made it)
    // (and a panel that was not)
    let guest = guest(app, client);
    if set.folders.is_empty() && session.folders.is_empty() && guest.is_none() {
        return None;
    }
    let p = app.project();
    // LUTs of the library; where stills and recordings of a project go that has no file yet
    let own = [support_dir().join("LUTs"), support_dir().join("Stills").join(&p.uuid), support_dir().join("Sound")];
    let own = if p.path.is_empty() { &own[..] } else { &own[..2] };
    let folders = set.with(&session, client).1;
    let Some(words) = guest else { return Some(Arc::new(pn_model::fence::Fence::new(&folders, own, WHOSE))) };
    // (a panel: the files of the project, and nothing beside them)
    if words == GUEST_PANEL {
        return Some(of_panel(&p, folders, own));
    }
    // (both, where the person has limited agents to folders as well)
    let of = |folders| Limits { by: vec![], folders };
    let folders = of(folders).with(&of(of_project(&p)), client).1;
    Some(Arc::new(pn_model::fence::Fence::new(&folders, own, words)))
}
/// Those of everybody who stands behind a call: what one of them may not reach is not reached.
pub(crate) fn fences<'a>(app: &App, who: impl Iterator<Item = &'a str>) -> Option<Arc<pn_model::fence::Fence>> {
    who.filter_map(|w| fence(app, w)).reduce(|a, b| Arc::new(pn_model::fence::Fence::clone(&a).and(Some(b))))
}
/// The same for what a server does itself, without the command (a job of its own that is stopped).
pub fn allowed(app: &App, actor: &str, tool: &str, args: &Value) -> Result<()> {
    let t = find(tool).with_context(|| format!("there is no tool '{tool}'"))?;
    admit(app, t, &Args::new(args.clone())?, actor)
}
/// Before a call of an agent runs.
pub(crate) fn admit(app: &App, t: &ToolDef, a: &Args, actor: &str) -> Result<()> {
    let Some(client) = actor.strip_prefix("agent:") else { return Ok(()) };
    // (a panel: the commands that the person has agreed to, wherever the call comes from)
    if let Some(p) = crate::panels::permit(client) {
        p.admits(client, t.name)?
    }
    let (set, session) = (app.limits.read().clone(), app.session_limits.read().clone());
    // (of another machine: what it was paired for)
    let unknown = crate::doors::is_unknown(client);
    let paired = if unknown { Some(LEAST.into_iter().collect()) } else { given(app, client) };
    if set.is_empty() && session.is_empty() && paired.is_none() {
        return Ok(());
    }
    let (scopes, folders) = set.with(&session, client);
    // (what came in a file is no program that does something by itself: it reads where programs may, and what it does is done by whoever runs it)
    let scopes = scopes.filter(|_| !client.starts_with(crate::doors::IMPORTED) || unknown);
    let scopes = match (scopes, paired) {
        (Some(a), Some(b)) => Some(a.intersection(&b).copied().collect()),
        (a, b) => a.or(b),
    };
    let whose = if unknown { NOBODY } else { WHOSE };
    if let Some(have) = scopes {
        for (s, w) in needed(app, t.name, a.raw()) {
            let has = if have.is_empty() { "nothing".into() } else { have.iter().map(|s| s.id()).collect::<Vec<_>>().join(", ") };
            ensure!(have.contains(&s), "not allowed: {w} needs the scope {}, {} has {has}. {whose}", s.id(), if unknown { "it" } else { client });
        }
    }
    // (a device that may write files is no guest: `fence`. What it makes or changes is held to its scopes and rights, as that of every agent)
    if let (Some(words), false) = (guest(app, client), unknown)
        && let Some(w) = not_for_guests(t.name, a.raw())
    {
        bail!("not allowed: {w} tells of this Mac and the person, not of the project. {words}")
    }
    if let Some(f) = fence(app, actor) {
        // whoever has the hand in the window goes wherever a person goes
        let hand = t.name == "ui_control" && !matches!(a.op(), "" | "state" | "menu") || t.name == "command_run" && a.str("id").is_some_and(|i| find(i).is_none());
        let list = || if folders.is_empty() { "those of the project".into() } else { pn_model::fence::few(&folders) };
        let python = t.name == "script" && a.op() == "run" && !tools::script::commands_alone(a.raw());
        ensure!(!python, "not allowed: a script of Python reaches every file; {client} is held to folders ({}). {whose}", list());
        ensure!(!hand, "not allowed: {} is the hand of a person in the window, which reaches every file; {client} is held to folders ({}). {whose}", t.name, list());
        let named = files::named(app, t.name, a.raw()).into_iter().map(|n| n.to_string_lossy().into_owned());
        if let Some(n) = files::mentioned(t.name, a.raw()).into_iter().chain(named).find(|n| !f.may_name(n)) {
            // (a panel is told so in a few words, not with every file of the project)
            if guest(app, client) == Some(GUEST_PANEL) {
                let within = if folders.is_empty() { String::new() } else { format!(" in the folders that agents may use ({})", list()) };
                bail!("not allowed: {n} is none of the files of the project{within}: {client} sees its file, its recordings and what it names, nothing beside them. {GUEST_PANEL}")
            }
            return Err(f.refused(&n));
        }
    }
    Ok(())
}
/// What a client has, as `app_info(topic=server)` says it.
pub(crate) fn of(app: &App, client: Option<&str>) -> Value {
    let Some(c) = client else { return json!({"scopes": ALL.map(Scope::id)}) };
    let (set, session) = (app.limits.read().clone(), app.session_limits.read().clone());
    let (scopes, folders) = set.with(&session, c);
    let scopes = match (scopes, given(app, c)) {
        (Some(a), Some(b)) => Some(a.intersection(&b).copied().collect()),
        (a, b) => a.or(b),
    };
    let mut o = json!({"scopes": scopes.map_or_else(|| ALL.map(Scope::id).to_vec(), |s| s.iter().map(|x| x.id()).collect())});
    if !set.folders.is_empty() || !session.folders.is_empty() {
        o["folders"] = json!(folders)
    }
    o["writes_into"] = json!(files::told_of(app));
    o
}
/// The settings say nothing of an agent any more that was removed: another one of its name has nothing of it.
pub(crate) fn forgotten(app: &App, client: &str) -> Result<()> {
    let Some(h) = app.prefs.read().clone() else { return Ok(()) };
    let list = h.list()?;
    let Some(t) = list.iter().find(|x| x["id"] == "agent_scopes").and_then(|x| x["value"].as_str()) else { return Ok(()) };
    let its = |p: &String| p.split_once(':').is_some_and(|(who, _)| crate::doors::written_name(who) == crate::doors::written_name(client));
    let parts = entries(t);
    if !parts.iter().any(its) {
        return Ok(());
    }
    let left = parts.into_iter().filter(|p| !its(p)).collect::<Vec<_>>().join("\n");
    h.set(&[("agent_scopes".to_string(), json!(left))].into_iter().collect())
}
impl App {
    /// The limits of this Mac (its settings).
    pub fn set_limits(&self, scopes: &str, folders: &str) -> Result<()> {
        *self.limits.write() = Limits::parse(scopes, folders)?;
        Ok(())
    }
    /// Limits of this session, from its start (`--scopes`, `--folders`); they hold beside those of the Mac.
    pub fn limit_session(&self, scopes: &str, folders: &str) -> Result<()> {
        *self.session_limits.write() = Limits::parse(scopes, folders)?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The list names what there is, each once; and whatever is not on it, a tool or an operation that is added among them, is not for guests.
    #[test]
    fn guests_have_what_is_on_their_list_and_nothing_else() {
        let mut seen = BTreeSet::new();
        for (t, ops) in GUESTS {
            assert!(seen.insert(*t), "{t} is there twice");
            let d = find(t).unwrap_or_else(|| panic!("{t}: there is no such tool"));
            assert_eq!(ops.is_empty(), d.ops.is_empty(), "{t}");
            ops.split(' ').filter(|o| !o.is_empty()).for_each(|o| assert!(d.ops.contains(&o), "{t} has no {o}"));
        }
        let (mut yes, mut no) = (0, vec![]);
        for t in tools::all().iter().filter(|t| !["batch", "command_run"].contains(&t.name)) {
            for op in t.ops.iter().copied().chain(t.ops.is_empty().then_some("")) {
                let a = if op.is_empty() { json!({}) } else { json!({"op": op}) };
                let on = GUESTS.iter().any(|(n, l)| *n == t.name && (l.is_empty() || l.split(' ').any(|o| o == op)));
                for (tool, a) in [(t.name, a.clone()), ("batch", json!({"ops": [{"tool": "timeline_get", "args": {}}, {"tool": t.name, "args": a}]})), ("command_run", json!({"id": t.name, "args": a}))] {
                    assert_eq!(not_for_guests(tool, &a).is_none(), on, "{tool} {a}");
                }
                if on { yes += 1 } else { no.push(format!("{} {op}", t.name)) }
            }
        }
        assert!(yes > 300 && no.len() > 250, "{yes} {}", no.len());
        for x in ["cache list", "audio_record devices", "capture devices", "project recover", "project opened", "project recent", "audio_process voices", "photo export_presets", "model list", "keywords list", "lut list", "device list", "prefs get"] {
            assert!(no.iter().any(|n| n == x), "{x} is for guests");
        }
        for (t, a) in [("no_such_tool", json!({"op": "list"})), ("timeline", json!({"op": "no_such_op"})), ("app_info", json!({"topic": "fonts"})), ("app_info", json!({"topic": "something new"})), ("schema_get", json!({"kind": "spaces"})), ("command_run", json!({"id": "project.open"}))] {
            assert!(not_for_guests(t, &a).is_some(), "{t} {a}");
        }
    }
}
