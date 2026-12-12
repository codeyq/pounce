//! What clients are shown of every tool before they ask (tools/list): short texts, and what all tools share said once (server instructions,
//! app_info topics). The whole of it is in schema_get(kind=tool).
use super::*;

/// What the server says of itself. The first 512 characters stand alone: some clients cut the rest.
pub const INSTRUCTIONS: &str = "Pounce is a professional video editor, colour grader and audio mixer. Work like an editor: import media, choose the colour transform per camera, \
build a timeline, trim, grade, mix, render. Look at your work with frame_get (pictures) and scope_read (numbers) and fix what you see. Every change is undoable (history), returns a \
diff and can be previewed with dry_run; use batch for several edits as one step. Start with app_info, then project_get.\n\n\
Objects have addresses: media:3, timeline:1, clip:12, node:12/1 (node 1 of clip 12), track:V1, fx:5, job:2. Times are seconds (\"4.5\"), frames (\"120f\"), timecode (\"01:00:04:12\") or \
words (\"playhead\", \"end\", \"clip:12.start\", \"+12f\"). Clips can be named by selectors: \"track:V1 and camera:sony\", \"selected\", \"ungraded\". \
schema_get describes every tool in full, parameter, effect, transition, generator and colour space; command_run reaches tools that are not listed here. \
Whole jobs have tools of their own: assemble (a film from footage, photos, music, a narration or a text), recipe (workflows, such as talking_head), variant (vertical and shorter versions, shorts out of a long film), subtitle, cover (thumbnails), sound_library (sound effects, music that is made for the film). \
Tools that change something take dry_run (rehearse, returns the diff), expect_rev (fail when the revision is another one) and label (name of the undo step). \
Files that exist are replaced only with overwrite=true, recordings, other sources and other projects never; what this session did not make, as moving files of the person, take_over, eject, taking off the lock of a project, writing outside of the project's folder and recording the microphone, \
only with the person's word (without a window: pounce mcp --allow replace,move,take_over,eject,unlock,place,record). job(op=list | wait) is for renders and long tools, render(op=cancel) stops either. \
Log footage (S-Log3, N-Log, D-Log M, Apple Log and others) is detected on import and colour managed; color_manage(op=cameras) shows what was decided and why, op=input_lut takes a camera maker's LUT instead.";
/// The instructions name this argument, as a word of its own. Words of plain text count as well (at, in, start), so this alone lets nothing be left
/// out of the list of tools: see `left_out`.
pub fn instructed(arg: &str) -> bool {
    INSTRUCTIONS.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == arg)
}
/// Shorter texts of the longest descriptions; nothing is claimed here that the full text does not say.
const BRIEF: &[(&str, &str)] = &[
    ("history", "op=undo, redo(count?), list(limit?, actor?, state?), jump(index) ; steps of one editor: undo(actor), revert(index) ; log(actor?, ...) calls of agents, as runs, steps(run?), replay ; export_log. More: schema_get."),
    ("app_info", "Version, capabilities, how-to by topic."),
    ("project_get", "Project state, playhead. fields: project, color, timelines, media, bins, history, jobs, cameras."),
    ("project_settings", "op=get ; set(values: {name, notes, rate, size:[w,h], sample_rate, scaling, monitoring, lut_dirs; of the active timeline: timeline_rate, timeline_size, timeline_sample_rate, start_timecode, drop_frame})."),
    ("render", "op=add(path?, preset? | settings?, from?, to?, start=true) queues job:<id> and renders it (neither: the timeline as it is); follow with job(op=wait). Container by the extension. settings as of param_get job:0: kind, codec, width, height, fit, rate, bitrate_mbps | quality, color_space, audio, ... ; set(job, ...; 0 = draft) ; start(job | jobs; none = all) ; pause, resume, cancel, duplicate(job) ; remove(job | jobs) ; move(job, index) ; check(job, deep?) ; presets ; validate ; clear finished ; patch(path, from, to): into a movie that is there ; live(path, at?, dur?): a Live Photo."),
    ("param_set", "Set parameters of objects (addresses as in param_get, or clip selectors). values: {\"position\":[100,0], \"opacity\":50, \"gain\":{\"master\":1.2}, \"fade_in\":\"12f\"}; {\"add\":0.3}, {\"mul\":1.1} ; null resets ; {\"keys\":[{\"t\":0,\"v\":0,\"interp\":\"bezier\"}]}: t counts seconds from the head of the clip as it was placed, {\"at\":...} instead is a time on the timeline ; at sets one key of what has keys ; [100,null] leaves a part ; {\"enabled\":false} takes it out. speed is a factor; names, labels, fades, color_space, rate, size are parameters too. Out of range: listed under clamped."),
    ("param_get", "Read parameters. target: clip:12, node:12/3 (12/1 = first node), fx:88, title:12, generator:12, transition:12.head|tail, window:5, track:A1, bus:B1, send:34, group:7, master, media:7, job:5 (job:0 = draft), project, timeline:3, marker:9, bin:2, still:4; or one: clip:12.opacity. all: with range and unit; at: of animation; why: from where."),
    ("grade", "Clip grades; primaries: param_set node:<clip>/<node>. op=get(clips) ; set_curve(clip, node? | targets, curve, points) ; apply(from, clips), copy(clip) ; reset(clips, node?) ; enable, disable(clips) ; look(clips, lut, mix) ; pipeline(clips, mode, lut, look) ; cdl_set(clips, slope, offset, power, sat), cdl_export(clips, path), cdl_import(path, clips) ; amf_export(clip, path), amf_import(path, clips) ; auto(clips) ; pick_white, pick_grey, pick_black(clip, xy) ; pick(clip | node, xy | patch, mode) the key ; warp(node, points) ; ripple(clips | group, mode, from?) ; match(clips, reference, at?) ; chart(clip) ; save(clip, name?, album?), saved, load(path, clips), saved_remove(path) ; trace(from_seq, to_seq?): grades of another edit ; before_after(clips): shown in the film. More: schema_get. Nodes, windows: command_run grade_node."),
    ("color_manage", "How camera code values reach the screen. op=get ; set(values: working, output, peak_nits, paper_white, drt, contrast, default, monitor_lut) ; spaces ; register(def), unregister, adopt, keep(space) ; cameras ; input(ids | clips, space, range?, exposure?, alike?) ; input_lut(ids | clips, lut, lut_input?): a LUT instead ; rule_set(match, mode, lut?, look?) for a camera, rule_remove(match) ; ocio(config), trim(target, values, clips) deliverables, hdr10plus | hdrvivid(path | media, to?), dolby(path?, to?) HDR metadata: schema_get."),
    ("edit", "op=split(at, tracks? | clips?) ; delete, ripple_delete(clips) ; lift, extract(from, to, tracks?) ; move(clips, dt | to, dtrack? +1 = up, mode) ; duplicate(clips, dt, dtrack) ; copy, cut(clips), paste(at, mode, dtrack) ; join(clips:[left]) ; enable, disable, link, unlink(clips) ; rename(name) ; label(value) ; close_gap(track, at), close_all_gaps(track?), insert_gap(at, dur) ; swap(clips:[a,b]) ; freeze(clips:[c], at, dur) ; nudge(clips, dt) ; paste_attributes, remove_attributes(clips, what?, keyframes?). from, to, tracks instead of clips: a range. ripple_tracks: which follow (default: sync lock). ; set(role) ; split_layers(clip) ; align_frame, distribute_frame(clips) pictures in line ; connect(clips) to the storyline. More: schema_get."),
    ("trim", "op=resize, ripple(clip, edge | edits, delta | to) ; roll(clip, edge | edits, delta) ; slip, slide(clip, delta) ; to_playhead(clips, edge, at?, ripple?) ; extend(clip, edge, to) ; set_source(clip, in, out: times of its media; ripples) ; dynamic(edits:[{clip, edge}], mode, to | delta | rate, seconds). delta: + = later. More: schema_get."),
    ("place", "3- and 4-point edits. source: \"media:7\", {media, in, out, duration, video, audio, speed} or {kind: title|generator|adjustment|compound|multicam, preset, generator, timeline, duration}; several: sources. in/out: times of the media; duration: on the timeline. mode: append (default, no at), insert (ripples), overwrite, on_top, replace (clip under at), fit_to_fill (fill), ripple_overwrite. range {in, out, sound_in, sound_out}: timeline marks, any three decide. More: schema_get."),
    ("frame_get", "op=frame(at | clip) ; grid(at:[times] | clips) ; contact_sheet(count | every, from?, to?) ; before_after(at | clip) ; media(ids, at seconds?) ; clip(clip | from, to; as) a stretch ; pixel(xy, radius?) as numbers. bypass_grades, raw: earlier stages; key=node:<clip>/<node>: its matte; stats adds numbers, scopes strips. command_run frame_save: files; frame_sheet: versions, stills, clips side by side. Crop, space, overlays: schema_get."),
    ("scope_read", "Scopes as numbers: luma/RGB percentiles (0..1), clipping, gamut %, nits (HDR), saturation, cast, Lab, noise. at: times; clips: middle frames. region: schema_get."),
    ("ui_control", "op=play(speed? | review), pause, seek(at), step(frames) ; state (page, selection, playhead; pointed: what the person points at) ; page(name) ; select(clips, objects) ; command(id, value?) ; menu(objects?) ; act(path, gesture, value) on elements of ui_snapshot(kind=tree) ; gesture(kind, path, value) ; script(value) ; set_view(values) ; scopes(values?) ; split(mode, value) ; stack (schema_get). Without a window: transport and state."),
    ("select", "Resolve selectors or phrases (\"V2 last clip\") to clips, with why; the nearest, what lies beside, ranges: schema_get."),
    ("timeline_get", "Tracks, clips, transitions, markers; filter: from/to, tracks, clips. format=compact (a line per clip), full or summary. events=gaps, cuts, source."),
    ("media_get", "Pool. text: words, field:value (cam, space, codec, fps, res, iso, lens, label, rating, used, kind, dur, date, reel, note, key, bin, offline, proxy, sure, sound), e.g. \"cam:zf -used:0\". fields: streams, meta, color, usage, peaks, rms."),
    ("media_import", "Import files and folders (recursive); detects the color space. Numbered pictures: stills, or one clip (as_sequence; rate). Folders become bins (bins=false: flat). First footage sets rate, size of new timelines. watch: schema_get."),
    ("project", "op=new(name?, path?, rate?, size?) ; open(path, version?: one of versions in its place, beside? the open one stays, readonly?) ; opened, activate(id) ; copy, paste, revert to saved, merge, seal (schema_get) ; save, save_as(path), save_copy(path) ; close ; autosave ; recover lists unsaved work (opens path), forget(path) ; validate: what is missing or has no effect ; versions(path?), restore(path) ; archive(path: empty folder, media=true) ; take_over: what another process has (held_by) ; recent(limit?), recent_remove(path). Unsaved work is kept (discard=true: not)."),
    ("timeline", "op=create(name, rate?, size?, video_tracks?, audio_tracks?, values?), from_media(media, name: all appended): activated ; activate, rename, duplicate, delete(timeline) ; set_range(in, out, sound_in?, sound_out?; \"\" clears one), clear_range ; settings(values?) ; cleanup(arrange?) ; merge(from) ; guides. More: schema_get."),
    ("batch", "Up to 500 operations as one step, all or nothing. ops: [{\"tool\":\"edit\",\"args\":{...}}]; \"$0.video.0\" is the first video clip of operation 0 ($$: a dollar)."),
    ("schema_get", "Describe anything. kind=tools (all), tool (id: full text and arguments), params (id: clip_video, clip_audio, node, window, title, track_audio), effect, transition, generator (id), or a list."),
    ("command_run", "Run any tool by id with args, also those not listed (schema_get kind=tools), or a command of the interface (cut.split; value), which needs the window."),
    ("job", "Renders (job:<id>) and long tools (job_...). op=list ; get(job) ; wait(job, timeout, at most 25 s): progress and results so far, again until done/failed/cancelled ; log(job). render(op=cancel, job) stops either."),
];
/// (text of an argument, its short form). Empty: the name, or the short text of the tool, says it.
const SHORT: &[(&str, &str)] = &[
    ("V1, A2...", ""),
    ("before_after: node:<clip>/<node> that is left out on the left; frame: the picture as it comes out of it.", ""),
    ("extend, dynamic: {clip, edge}.", "{clip, edge}"),
    ("dynamic (default ripple), extend (default roll).", ""),
    ("V1, A1...", ""),
    ("Node addresses (node:12/3).", ""),
    ("media:7 ...", ""),
    ("job:<id> or job_...", ""),
    ("Include linked audio/video (default true).", ""),
    ("Include linked clips (default true).", ""),
    ("Label color (orange, blue, ...).", ""),
    ("paste_attributes: which (default all but speed).", ""),
    ("Skipped when everything is started.", ""),
    ("Clip id or selector matching one clip.", ""),
    ("Detail (default full).", ""),
    ("Curve (rgb: red, green and blue alike).", ""),
    ("Album (folder) of a saved grade.", ""),
    ("auto/match strength 0..1", ""),
    ("0..1", ""),
    ("Longer clips faster.", ""),
    ("split.", ""),
    ("Creative look LUT (path or builtin:<id>).", ""),
    ("Space the LUT emits (default rec709).", ""),
    ("New position, 0 = first.", ""),
    ("Value of the gesture or command; the script; split: grid or parts.", ""),
    ("Max items (default 100).", ""),
    ("Max clips (default 300).", ""),
    ("Default 2.", ""),
    ("Seconds to wait (max 25).", ""),
    ("Target video track (V1...).", ""),
    ("Target audio track (A1...).", ""),
    ("Clip (middle frame).", ""),
    ("[{tool, args}]", ""),
    ("LUT path or builtin:<id>.", ""),
    ("Operations: [{tool, args}].", ""),
    ("Do not keep unsaved work of your own; forget: whose it is wants that.", ""),
    ("Project file path (.pounce).", ""),
    ("op=gesture: scroll, momentum, pinch, smart_zoom, swipe, force_click, touch.", ""),
    ("open: a file of op=versions, opened in the place of path and not saved yet.", ""),
    ("Only items not used in any timeline.", ""),
    ("Output width in px (grids: total); default 1280, or less: what nobody asked a size for is at most 1568 px and 1600 tokens.", "Px (grids: total); unasked at most 1568 px, 1600 tokens."),
    ("Camera make/model contains.", ""),
    ("Add the numbers of scope_read.", ""),
    ("node:<clip>/<node> whose key is shown.", ""),
    ("Explain where the values come from.", ""),
    ("Include defaults and ranges.", ""),
    ("Render at once (default true).", ""),
    ("Add a number when the file exists.", ""),
    ("Value of an interface command.", ""),
    ("Tool name, or id of an interface command.", ""),
    ("Entries to list (newest last).", ""),
    ("Time offset, may be negative.", ""),
    ("Address of an object or of one parameter.", ""),
    ("Several addresses or clip selectors.", ""),
    ("What to place: \"media:7\" or an object.", ""),
    ("Command id, e.g. cut.split.", ""),
    ("basic, streams, meta, color, usage", ""),
    ("Bin id or name; bin:0 the main one; a smart bin gives what it shows; bins that Pounce fills: bin:all, bin:unused, bin:offline, bin:rejected, bin:unsure, bin:camera-1a2b.", "Also bin:all|unused|offline|rejected|unsure."),
    ("Key repeats: joins the same edit of the last second in one undo step.", ""),
    ("Key repeats: joins the same change of the last second in one undo step.", ""),
    ("Space the LUT expects: auto (default, judged from the LUT name, else the clip's own), native (no conversion) or a color-space id.", ""),
    ("Job parameters: {\"codec\": \"prores422_hq\", \"size\": [1920,1080], \"file_name\": \"{timeline} {size}\", ...}.", ""),
    ("Render although the check finds errors (offline media, disk space).", ""),
    ("Frame rate for new timelines, e.g. \"60\", \"23.976\", \"30000/1001\".", ""),
    ("Folders become bins, as they are nested (default true).", ""),
    ("Numbered pictures are one clip.", ""),
    ("Node id (default first) or address node:<clip>/<node>.", ""),
    ("Also look at pictures and listen to the mix (slow).", ""),
    ("job:<id>, job:0 = draft; cancel: also job_... of a long tool", ""),
    ("Addresses to select: node:12/1, media:3, track:V1.", ""),
    ("Output width in px (grids: total); default 1280, or less: what nobody asked a size for is at most 1568 px and 1600 tokens.", ""),
    ("op=pixel: [x, y] in pixels of the frame, or a list of them.", "Pixels, or a list of them."),
    ("op=pixel: 0..64.", ""),
    ("Absolute paths of files or folders (~ allowed).", "Files or folders."),
    ("Sections to return; default all except history.", ""),
    ("Also when nothing is left of a timeline that a compound shows.", ""),
    ("Undo label; for op=label the label color via value.", "Undo label."),
    // what the text of the tool says already, or the name
    ("[width,height]", ""),
    ("Signed amount, + = later.", ""),
    ("Track offset (+1 = up).", ""),
    ("Space the LUT expects: auto, native or an id.", ""),
    ("op=dynamic (default ripple).", ""),
    ("op=clip.", ""),
    ("as=tape: order.", ""),
    ("op=resize: cover the neighbour.", ""),
    ("paste_attributes, remove_attributes: which (default all but speed, fades, input).", ""),
    ("Attributes: with their keyframes (default), the keyframes alone, or values without.", ""),
    ("What becomes of four points that do not agree.", ""),
    ("Marks of the timeline: {in?, out?, sound_in?, sound_out?}.", ""),
    ("Track offset (+1 = up).", "+1 = up."),
    ("as=tape: order.", "as=tape."),
    ("op=dynamic: {clip, edge}.", ""),
    ("op=dynamic: playing speed, negative = backwards.", ""),
    ("op=dynamic: how long it played.", ""),
    ("Calls with the same word join into one undo step.", ""),
    ("Answer no longer than this; left_out says what is missing.", ""),
    ("Every layer of a Photoshop document and every page of a PDF as an item of its own (blend mode and opacity of a layer are in its metadata).", ""),
    ("Frame rate of image sequences (24, 23.976, 60000/1001); default: what the files say, else the timeline's.", ""),
    ("as=tape: second of the tape.", ""),
    ("click, double_click, right_click, hover, drag, drag_to, scroll, set, type, key.", "click, drag, set, type, ..."),
    ("op=clip: budget of a strip (default 1200; tokens_estimate is returned).", ""),
    ("Go through beside edits of others that touch something else.", ""),
    ("Control points 0..1. Hue/sat curves: y 0.5 = neutral. pick: places of a sweep.", "0..1; hue, sat curves: y 0.5 = neutral."),
    ("op=clip as=video: return the movie itself.", ""),
    ("op=clip: frames per second of the strip.", ""),
    ("op=clip as=video (default 2000000).", ""),
    ("log: only calls that changed something.", ""),
    ("log: only calls with a smaller number.", ""),
    ("log: one line per call, or everything.", ""),
    ("log: only calls that failed.", ""),
    ("log: only this tool.", ""),
    ("export_log: file (.jsonl).", ""),
    ("person, agent:<client>, cli.", ""),
    ("History index (list shows them).", ""),
    ("compact: bins and timelines as lines.", ""),
    ("Place in the frame, 0..1 from the top left.", ""),
    ("Space the LUT expects: auto, native or an id.", "auto, native or an id."),
    ("Name of a saved grade.", ""),
    ("auto/match strength 0..1", "0..1"),
    ("pick_white, pick_black: take the colour out of the place and leave its lightness.", ""),
    ("pick: two corners, x, y, x, y.", "x, y, x, y"),
    ("Edit points to go on from: {clip, edge}.", "{clip, edge}"),
    ("What is nearest to at.", ""),
    ("Side of an edit: in, out, both.", ""),
    ("pipeline: managed, lut, bypass or inherit; pick: replace, add or subtract; ripple: exact, offset, percentage or append.", ""),
    ("Space the LUT emits (default rec709).", "Default rec709."),
    ("[width, height] for new timelines.", ""),
    ("Max items (default 100).", "Default 100."),
    ("Max clips (default 300).", "Default 300."),
    ("archive: copy media files too (default true).", ""),
];
/// Arguments that are taken and not listed: what every tool means the same by is named in `INSTRUCTIONS` (the tests read that text), the name of the undo
/// step and rehearsing; and what one tool has beside its work (`MORE`), of which its short text says that schema_get has it. Nothing is refused for not
/// being listed: calls are checked by the full schema, and the short one does not close itself.
fn left_out(t: &ToolDef, k: &str, p: &Value) -> bool {
    k == "label" && p["description"] == UNDO_LABEL || k == "dry_run" || more(t.name).contains(&k)
}
/// The log of what agents called, where a selection goes on from, and what is rare in placing (a refusal names four_point).
const MORE: &[(&str, &[&str])] = &[
    ("history", &["tool", "changes", "failed", "before", "format", "path", "overwrite", "run", "step", "move"]),
    // how a single frame is shown, beside which one
    ("frame_get", &["crop", "space", "overlays", "embed", "max_bytes", "channel"]),
    ("place", &["four_point", "new_tracks", "linked", "clip", "scale", "duration", "point", "angle"]),
    ("timeline", &["arrange", "remove_empty", "clips", "from", "changes", "guides"]),
    ("media_import", &["watch", "stop"]),
    ("edit", &["role", "clip", "anchor", "reference", "axis"]),
    // two copies that went their ways, what is copied between open projects, a project that is locked
    ("project", &["recovery", "on", "ids", "bin", "base", "a", "b", "resolve", "prefer"]),
    ("ui_control", &["seqs"]),
    ("trim", &["keep_sync"]),
    ("select", &["nearest", "edits", "dir", "from", "to", "kind", "av", "tracks", "at"]),
    ("scope_read", &["region", "zones"]),
    // nine places for a grade, beside the library; by what a grade is matched
    ("color_manage", &["alike", "target", "whole", "show", "remove", "config", "display", "view", "looks", "text", "path", "media", "to", "overwrite", "analyze"]),
    ("grade", &["project", "before", "words", "from_seq", "to_seq", "rules", "choose", "memory", "method", "space", "plane", "range", "chart", "quad", "patches", "columns", "white", "display"]),
];
/// Arguments of a tool that its short text leaves to schema_get.
pub fn more(tool: &str) -> &'static [&'static str] {
    MORE.iter().find(|m| m.0 == tool).map_or(&[], |m| m.1)
}
/// Titles that say no more than the name ("Undo history" says more than history). They are not in the list; people see the name there. Those of param_set,
/// media_import and color_manage stay: a person is asked about them.
const NAMED: &[&str] = &["grade", "job", "project", "project_settings", "timeline", "trim", "media_get", "param_get", "frame_get", "timeline_get", "project_get", "batch", "edit"];
pub fn says_the_name(t: &ToolDef) -> bool {
    NAMED.contains(&t.name)
}
const UNDO_LABEL: &str = "Undo label.";
pub(crate) fn brief(t: &ToolDef) -> &'static str {
    BRIEF.iter().find(|b| b.0 == t.name).map_or(t.desc, |b| b.1)
}
/// The arguments as they are listed: what every tool means the same by is not explained in each.
pub(crate) fn schema(t: &ToolDef) -> Value {
    let mut s = t.input_schema();
    crate::check::unbound(&mut s);
    without_defaults(&mut s);
    let text = |v: Value| v["description"].as_str().unwrap_or("").to_string();
    let (time, clips, tl, dur, ripple) = (text(time_s()), text(clips_s()), text(tl_s()), text(dur_s("")), text(crate::ripple::arg()));
    let Some(props) = s["properties"].as_object_mut() else { return s };
    props.retain(|k, p| !left_out(t, k, p));
    for (k, p) in props.iter_mut() {
        let d = p["description"].as_str().unwrap_or("").to_string();
        let short = match k.as_str() {
            "dry_run" | "expect_rev" | "op" => String::new(),
            "timeline" if d == tl => String::new(),
            _ if d == time || d == clips => String::new(),
            _ if d == ripple => String::new(),
            _ if d.ends_with(&dur) && !dur.is_empty() => {
                let own = d[..d.len() - dur.len()].trim();
                SHORT.iter().find(|x| x.0 == own).map_or(own, |x| x.1).to_string()
            }
            _ => SHORT.iter().find(|x| x.0 == d).map_or_else(|| d.clone(), |x| x.1.into()),
        };
        // a few plain words say no more than the name does
        let plain = short.trim_end_matches('.');
        let short = if plain.len() <= 24 && !plain.contains(['<', '[', ':', '(', '0', '1', '2', '.', '=', '+']) { String::new() } else { short };
        // long lists of words are in the whole schema, and in what a wrong one is answered with
        if p["items"]["enum"].as_array().is_some_and(|l| l.len() > 12) {
            p["items"] = json!({"type": "string"});
        }
        if let Some(o) = p.as_object_mut().filter(|_| short != d) {
            if short.is_empty() { o.remove("description") } else { o.insert("description".into(), json!(short)) };
        }
    }
    s
}
fn without_defaults(s: &mut Value) {
    match s {
        Value::Object(m) => {
            if m.get("additionalProperties").is_some_and(Value::is_boolean) {
                m.shift_remove("additionalProperties");
            }
            m.values_mut().for_each(without_defaults)
        }
        Value::Array(l) => l.iter_mut().for_each(without_defaults),
        _ => {}
    }
}
/// Arguments that are times or lengths, and other names under which arguments are taken: part of schema_get(kind=tool).
pub(crate) fn about_arguments(t: &ToolDef) -> Value {
    let s = t.input_schema();
    let text = |v: Value| v["description"].as_str().unwrap_or("").to_string();
    let (time, dur) = (text(time_s()), text(dur_s("")));
    let (mut times, mut lengths) = (vec![], vec![]);
    let empty = serde_json::Map::new();
    let props = s["properties"].as_object().unwrap_or(&empty);
    for (k, p) in props {
        let d = p["description"].as_str().unwrap_or("");
        if d == time || k == "at" {
            times.push(k)
        } else if d.ends_with(&dur) {
            lengths.push(k)
        }
    }
    let mut o = json!({});
    if !times.is_empty() {
        o["times"] = json!({"arguments": times, "accepted": "seconds (4.5 or \"4.5s\"), frames \"120f\", timecode \"00:00:04:12\", playhead, start, end, in, out, marker:name, clip:12.start|mid|end, +12f / -1s from the playhead"})
    }
    if !lengths.is_empty() {
        o["lengths"] = json!({"arguments": lengths, "accepted": "seconds (1.5), frames \"36f\", timecode"})
    }
    let mut also: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    for (other, own) in crate::args::OTHER_NAMES.iter().filter(|(a, b)| props.contains_key(*b) && !props.contains_key(*a)) {
        also.entry(own).or_default().push(other)
    }
    for (_, _, other, own) in crate::args::OTHER_NAMES_OF.iter().filter(|x| x.0 == t.name) {
        also.entry(own).or_default().push(other)
    }
    if !also.is_empty() {
        o["also_accepted"] = json!(also)
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listings_are_short_and_lead_to_the_rest() {
        for b in BRIEF {
            let t = find(b.0).unwrap_or_else(|| panic!("no tool {}", b.0));
            assert!(t.core || t.name == "command_run", "{} is not listed", b.0);
            assert!(b.1.len() < t.desc.len() + 120, "{}: the short text is longer than the full one", b.0);
            // every operation is named in the short text too
            for op in t.ops {
                assert!(b.1.contains(op) || ["list", "set", "unlink"].contains(op), "{} op={op} is missing in its short text", b.0);
            }
        }
        let mut n = 0;
        for t in tools::all().iter().filter(|t| t.core || t.name == "command_run") {
            n += brief(t).len() + schema(t).to_string().len();
            // the same arguments with the same types
            let (a, b) = (t.input_schema(), schema(t));
            // these two may be left out, and only because the text of the instructions names them; and what the short text leaves to schema_get. Every
            // other argument is listed, whatever words the text has
            let may = |k: &str| ["label", "dry_run"].contains(&k) && instructed(k) || more(t.name).contains(&k) && brief(t).contains("schema_get");
            let listed = |k: &str| b["properties"].get(k).is_some();
            let names = |v: &Value| v["properties"].as_object().unwrap().iter().filter(|(k, _)| listed(k) || !may(k)).map(|(k, p)| (k.clone(), p["type"].clone(), p["enum"].clone())).collect::<Vec<_>>();
            assert_eq!(names(&a), names(&b), "{}", t.name);
            assert!(crate::GESTURE.iter().all(|k| a["properties"].get(k).is_none()), "{}", t.name);
        }
        // what a client gets is measured on the wire (`the_list_of_tools_is_short_on_the_wire`)
        assert!(n < 26_000, "tools/list would have {n} bytes of texts and schemas");
    }
    /// What is not shown is taken as ever: the shown schema does not close itself and asks for no more than the full one, schema_get has every argument
    /// with its words, and so has the manual. Every argument of `MORE` is one of its tool.
    #[test]
    fn what_is_not_listed_is_there_for_the_asking() {
        let app = App::new(pn_engine::Engine::new());
        let get = |tool: &str, a: Value| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        let mut hidden = 0;
        for t in tools::all().iter().filter(|t| t.core || t.name == "command_run") {
            let (full, shown) = (t.input_schema(), schema(t));
            assert_ne!(shown["additionalProperties"], json!(false), "{}", t.name);
            assert_eq!(full["required"], shown["required"], "{}", t.name);
            let has = |v: &Value| v["properties"].as_object().unwrap().keys().cloned().collect::<Vec<_>>();
            let o = get("schema_get", json!({"kind": "tool", "id": t.name}));
            assert_eq!(has(&o["input_schema"]), has(&full), "{}", t.name);
            let page = get("help", json!({"op": "get", "id": format!("command:{}", t.name), "language": "en"}));
            let page = page["text"].as_str().unwrap_or_else(|| panic!("{page}")).to_string();
            let (_, table) = page.split_once("\nArguments:\n").unwrap();
            for k in has(&full).iter().filter(|k| shown["properties"].get(k.as_str()).is_none()) {
                hidden += 1;
                assert!(o["input_schema"]["properties"][k]["type"].is_string(), "{}.{k}", t.name);
                // (its own line, with what it is: the word stands in many places)
                assert!(format!("\n{table}").contains(&format!("\n- {k} (")), "{}.{k} has no line in the manual", t.name);
            }
        }
        assert!(hidden > 30, "{hidden}");
        for (tool, args) in MORE {
            let full = find(tool).unwrap().input_schema();
            assert!(args.iter().all(|k| full["properties"].get(k).is_some()), "{tool}");
        }
    }
    #[test]
    fn schema_get_names_times_and_other_names() {
        let app = App::new(pn_engine::Engine::new());
        let o = app.call(&Ctx::none(), "schema_get", json!({"kind": "tool", "id": "edit"})).unwrap().json;
        assert_eq!(o["times"]["arguments"], json!(["at", "from", "to"]), "{o}");
        assert!(o["lengths"]["arguments"].as_array().unwrap().contains(&json!("dt")), "{o}");
        assert!(o["also_accepted"]["dur"].as_array().unwrap().contains(&json!("duration")), "{o}");
        assert!(o["description"].as_str().unwrap().len() > brief(find("edit").unwrap()).len());
    }
}
