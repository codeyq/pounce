use super::*;
use pn_model::limits;
use pn_model::edit as ed;
use pn_model::edit::{PlaceMode, SourceSpec};
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "timeline", title: "Timelines", zh: "时间线", core: true, ro: false, destr: true, idem: false, ops: &["create", "from_media", "activate", "rename", "duplicate", "delete", "set_range", "clear_range", "settings", "cleanup", "merge", "guides"],
            desc: "op=create(name, rate?, size? [w,h], video_tracks?, audio_tracks?, values?: as op=settings, start_timecode among them) and activate it; from_media(media:[ids], name) builds a timeline with all clips appended, rate/size from the first video; activate/rename/duplicate/delete(timeline); set_range(in, out, sound_in?, sound_out?: marks of the sound where they are others) marks, one or several, \"\" clears one; clear_range ; settings(values?: what this timeline has of its own: rate, size, scaling (of pictures of another shape: fit|fill|stretch|none, for clips whose fit is not set), output (colour space) and peak_nits, sample_rate, loudness_lufs and true_peak (what its meters aim at), start_timecode, drop_frame; null = the project's) sets them and returns all of them ; cleanup(arrange?: lowest (every clip onto the lowest track that it can have), compact (tracks come together where one has room for all of the next one), by_type (pictures, titles and graphics, adjustments on tracks of their own); clips?: only these; remove_empty=true: tracks with nothing on them and nothing set on them go) puts the tracks of pictures in order: what is seen stays the same at every time ; merge(from: another timeline, or a state of this one (timeline:3@snapshot:<name>, @rev:12, @/path/to.pounce), changes?: `key` of rows of timeline_compare(a=this one, b=from) or a row's parts, none: all) takes differences over: all of them, and this timeline is as that one. ; guides(guides: [{upright, at (a part of the frame), color?, locked?}]; all of them, [] = none; without it they are told): lines of one's own in the viewer.",
            schema: || obj(json!({"timeline": tl_s(), "guides": json!({"description": "op=guides.", "type": "array", "items": {"type": "object", "properties": {"upright": {"type": "boolean"}, "at": {"type": "number"}, "color": {"type": "string"}, "locked": {"type": "boolean"}}, "additionalProperties": false}}), "name": st("Name."), "rate": st("Frame rate."), "size": nums("[width,height]"), "video_tracks": int("Default 2."), "audio_tracks": int("Default 2."), "media": strs("Media ids in order."), "in": time_s(), "out": time_s(), "sound_in": time_s(), "sound_out": time_s(), "values": free("op=settings."), "arrange": en(&["lowest", "compact", "by_type"], "cleanup."), "remove_empty": boolean("cleanup (default true)."), "clips": clips_s(), "from": st("merge: timeline:4, or timeline:3@<state>."), "changes": strs("merge: keys (+clip:4, clip:7, clip:7.place).")})), run: timeline }.into(),
        D { name: "timeline_get", title: "Read timeline", zh: "读取时间线", core: true, ro: true, destr: false, idem: true, ops: &[],
            desc: "Tracks, clips, transitions, markers of a timeline. Filter with from/to, tracks, clips. format=compact (default: one line per clip: id, frame range [start..end), timecode, name, source seconds, flags) or full (all properties) or summary (one line per track, for large timelines). events=gaps lists the gaps of the video tracks, or of tracks when given; events=cuts the edit points (with tracks: of those); events=source the shots of the video tracks in the order they were recorded. Every track shows its name and, when they are not the usual ones, locked, muted, solo, sync_lock, target, volume, label.",
            schema: || obj(json!({"timeline": tl_s(), "from": time_s(), "to": time_s(), "tracks": strs("V1, A2..."), "clips": clips_s(), "format": en(&["compact", "full", "summary"], "Detail level."), "events": en(&["gaps", "cuts", "source"], "Extra lists."), "limit": int("Max clips (default 300)."), "max_tokens": int("Answer no longer than this; left_out says what is missing.")})), run: timeline_get }.into(),
        D { name: "place", title: "Place media on the timeline", zh: "放置素材", core: true, ro: false, destr: false, idem: false, ops: &[],
            desc: "Three/four-point editing. source: \"timeline:5\" (the clips between its in and out, with their grades) or {media:\"media:7\", in, out, duration, video:true, audio:true, speed, sound_streams:[1]} or {kind:title|generator|adjustment|compound|multicam, preset, generator (also a shape or callout: shape/star, callout.arrow; or a template of the library: template:Name), timeline, duration}. in/out are source times (seconds, or frames of the source: \"60f\" of 120 fps media is half a second); duration is the exact length on the timeline (frames of the timeline), instead of out: what is placed is cut there whatever the source rate. mode: append (default), insert (ripples all tracks with sync lock; ripple_tracks chooses), overwrite, on_top, replace (clip under at), fit_to_fill (needs fill duration), ripple_overwrite, nearest_insert (inserts at the cut nearest to at, default the playhead, of the tracks that the source goes to; nothing is split; target_cut says where). Several sources may be given in sources (placed one after another). range: {in?, out?, sound_in?, sound_out?} of the timeline with the marks of the source: any three decide, an out without an in is met (back-timed), at is the playhead where no mark is; four that do not agree are refused unless four_point says what becomes of them (fit, or which one is ignored). sound_streams: which streams of its sound (all but an ambisonic one that lies beside others). decompose=true of a timeline: its clips in the place of one clip that shows it (not given: what the timeline says, its parameter decompose). sound_in, sound_out of source and range: the sound has its own ends and stays in sync. Returns {video:[clip ids], audio:[clip ids], start, end} (several sources: placed:[...]), so a batch refers to the new picture clip as $0.video.0. mode=timecode_overlay(source): over what was recorded at the same time, by timecode, on the first free track above (picture alone; source.audio=true with its sound) ; mode=synced_angle(angle: media:7, at?, duration?): a recording that was running then, from there on (media_sync op=angles lists them) ; mode=close_up(at?, clip?, scale=1.6, duration?, point?): no source; the shot that is seen at `at` once more on a free track above it, closer, framed on its largest face (its middle comes to [0.5, 0.42] of the frame; nothing outside of the picture is shown), from there to its end.",
            schema: || obj(json!({"source": json!({"description": "What to place: \"media:7\" or an object.", "anyOf": [{"type": "string"}, {"type": "object", "additionalProperties": true}]}), "sources": json!({"type": "array", "description": "Several sources in order.", "items": {"anyOf": [{"type": "string"}, {"type": "object", "additionalProperties": true}]}}), "mode": en(&["append", "insert", "overwrite", "on_top", "replace", "fit_to_fill", "ripple_overwrite", "nearest_insert", "close_up", "timecode_overlay", "synced_angle"], "Edit mode."), "angle": st("synced_angle: a recording (media:7)."), "clip": st("close_up: the shot (default: what is seen at at). replace: what is replaced. Else: where it begins."), "scale": num("close_up: how much closer (default 1.6)."), "duration": dur_s("close_up: how long (default: to its end)."), "point": nums("close_up: what it is framed on, parts of the frame [x, y], instead of a face."), "at": time_s(), "track": st("Target video track (V1...)."), "audio_track": st("Target audio track (A1...)."), "fill": dur_s("fit_to_fill duration."), "range": super::points::range_s(), "four_point": en(super::points::FOUR, "What becomes of four points that do not agree."), "new_tracks": boolean("false: refused where a track would have to be made (default true: it is made)."), "linked": boolean("false: an insert cuts and opens its own tracks alone, not those of the linked partners of what it falls into."), "ripple_tracks": crate::ripple::arg(), "timeline": tl_s()})), run: place }.into(),
        D { name: "edit", title: "Edit clips", zh: "剪辑操作", core: true, ro: false, destr: true, idem: false, ops: &["split", "delete", "ripple_delete", "lift", "extract", "move", "copy", "duplicate", "paste", "cut", "join", "enable", "disable", "link", "unlink", "rename", "label", "close_gap", "close_all_gaps", "insert_gap", "swap", "freeze", "nudge", "paste_attributes", "remove_attributes", "set", "split_layers", "align_frame", "distribute_frame", "connect"],
            desc: "op=split(at, tracks? | clips?) ; delete/ripple_delete(clips, ripple_tracks?); lift/extract(from,to,tracks?): what is taken out is on the clipboard, paste at from puts it back (mode=overwrite after a lift, insert after an extract) ; move(clips, dt? | to?, dtrack?, mode=overwrite|insert) ; duplicate(clips, dt, dtrack?) ; copy/cut(clips) to the clipboard, paste(at, mode=overwrite|insert, dtrack) ; join(clips:[left]) through edits ; enable/disable(clips, linked?) ; link/unlink ; rename(name) ; label(value: a label color) ; close_gap(track, at) ; close_all_gaps(track?) ; insert_gap(at, dur) ; swap(clips:[a,b]) exchanges two neighbours with what is linked to them ; freeze(clips:[c], at, dur) inserts a freeze frame ; nudge(clips, dt) ; paste_attributes(clips, what?, keyframes?) puts attributes of the copied clip onto clips ; remove_attributes(clips, what, keyframes?) takes them away ; set(clips, role: dialogue, music, sfx, ambience, broll, titles, a name of one's own, or none) what clips are for: selector role:music, colour, job setting roles, stems. keyframes: with, only, without. linked=false edits only the named clips (lift, extract without tracks: each track by itself); without it an edit that would change a linked clip on a locked track is refused. Where nothing of a timeline that others show would be left it is refused without force=true. A range of time instead of clips: from, to, tracks (none: all that are not locked; named ones are taken by themselves), for split (cuts it out, its clips are in the answer: \"$0.clips\" in a batch is what speed or an effect is put on), delete, ripple_delete, copy, cut, move(dt), nudge, duplicate, enable, disable, unlink, rename, label, paste_attributes, remove_attributes: as a split at both ends and the operation on what lies between. split_layers(clip): a picture with layers (PSD, TIFF files of Photoshop) becomes them, a clip on a track of its own each, with their blend, opacity and place. ; align_frame(clips, anchor=left|center|right|top|middle|bottom, reference=frame|safe|selection|clip:N, at?) puts that edge (or the middle) of what is seen of each picture onto the frame, the title-safe area, the box around all of them, or another clip, which stays; of a title the letters and their box count, of a shape what is drawn ; distribute_frame(clips, axis=x|y, anchor=space|left|center|right|top|middle|bottom, reference=selection|frame|safe, at?) even spaces between them, or their edges or middles at even distances: the outer ones stay (selection) or touch the frame or the safe area. Both measure at at (default the playhead) and change the position (after Corner Pin its corners); one with keyframes gets one there; boxes before and after are in the answer. ; connect(clips, clip?) connects clips of other tracks to a clip of the primary storyline (V1; default the one under each head): in a gapless timeline (timeline op=settings values.mode=gapless) they move with it, and what moves so goes to another track rather than covering a clip. There every clip off V1 is connected, V1 has no gaps (a gap that an edit leaves closes; lift and insert_gap on it are refused; resize ripples; a clip that is moved along it or onto it goes between two others).",
            schema: || obj(json!({"clips": clips_s(), "anchor": en(&super::align_frame::SPACING, "align_frame, distribute_frame: the edge or middle that is put in line (distribute: space = even gaps)."), "reference": st("align_frame, distribute_frame: frame, safe, selection, or a clip that stays (clip:12)."), "axis": en(&["x", "y"], "distribute_frame: across (x) or up and down (y)."), "clip": st("split_layers: the clip. connect: the clip of the primary storyline."), "at": time_s(), "from": time_s(), "to": time_s(), "tracks": strs("V1, A1..."), "track": st("Track."), "dt": dur_s("Time offset, may be negative."), "dtrack": int("Track offset (+1 = up)."), "mode": en(&["overwrite", "insert"], "Move/paste mode."), "dur": dur_s("Duration."), "name": st("Name."), "label": st("Undo label; for op=label the label color via value."), "value": st("Label color (orange, blue, ...)."), "linked": boolean("Include linked audio/video (default true)."), "role": st("set: the role."), "what": json!({"type": "array", "items": {"type": "string", "enum": super::attributes::NAMES}, "description": "paste_attributes, remove_attributes: which (default all but speed, fades, input)."}), "keyframes": en(&["with", "only", "without"], "Attributes: with their keyframes (default), the keyframes alone, or values without."), "merge": boolean("Key repeats: joins the same edit of the last second in one undo step."), "ripple_tracks": crate::ripple::arg(), "force": force_s(), "timeline": tl_s()})), run: edit }.into(),
        D { name: "trim", title: "Trim", zh: "修剪", core: true, ro: false, destr: false, idem: false, ops: &["resize", "ripple", "roll", "slip", "slide", "to_playhead", "extend", "set_source", "dynamic"],
            desc: "op=resize/ripple(clip, edge=head|tail, or edits, delta | to; a ripple moves what begins behind the edit on every track with sync lock, all by the same amount; what spans the edit there, such as music, is never cut: see ripple_tracks) ; roll(clip or edits, delta | to: moves the cut at the clip's head, or between clip and next when edge=tail) ; edits:[{clip, edge}] several edges as one, each once, by the most that all can give: a cut named on both sides rolls; in a ripple heads go against tails (all open or all close), several at one time open it once ; slip(clip, delta) content later ; slide(clip, delta) ; to_playhead(clips, edge, at?, ripple?) ; extend(clip+edge or edits, to? (the playhead), mode=roll|ripple|resize) edits to one place, each as far as it can: edits:[{requested_f, applied_f}] ; set_source(clip, in, out): the part of its media that the clip shows, in times of the media (seconds, or \"36f\" of it). The clip keeps its start, speed and direction (a reversed one begins at out); its length becomes (out - in) / speed and what begins behind it moves with its end (a ripple). Linked partners go along by the same amounts. All of it or a refusal with what there is; in and out that are not given stay ; dynamic(clip+edge or edits:[{clip, edge}], mode=ripple|roll|resize, to | delta | rate and seconds) edges moved while they play: by the same amount, the most all of them can give. Returns the applied delta (clamped by media handles and neighbours). keep_sync=true (ripple, to_playhead with ripple, extend and dynamic with mode=ripple; one edit, or those that lie at one time): every track stays in sync with every other one: what spans the edit on another track loses what is closed, or is cut and padded with what is opened (kept_in_sync in the result), and a locked track with something behind it stops the edit. overwrite=true lets resize cover the neighbour instead of stopping at it.",
            schema: || obj(json!({"clip": st("Clip id or selector matching one clip."), "clips": clips_s(), "edge": en(&["head", "tail"], "Which edge."), "delta": dur_s("Signed amount, + = later."), "to": time_s(), "at": time_s(), "in": st("First media time."), "out": st("Media time of the end."), "ripple": boolean("Ripple later clips."), "overwrite": boolean("op=resize: cover the neighbour."), "edits": objs("Several edges: {clip, edge}."), "mode": en(&["ripple", "roll", "resize"], "dynamic (default ripple), extend (default roll)."), "rate": num("op=dynamic: playing speed, negative = backwards."), "seconds": num("op=dynamic: how long it played."), "pass": st("Calls with the same word join into one undo step."), "merge": boolean("Key repeats: joins the same edit of the last second in one undo step."), "linked": boolean("Include linked clips (default true)."), "keep_sync": boolean("A ripple: no track loses sync, by trimming or padding what spans the edit."), "ripple_tracks": crate::ripple::arg(), "timeline": tl_s()})), run: trim }.into(),
        D { name: "track", title: "Tracks", zh: "轨道", core: false, ro: false, destr: true, idem: false, ops: &["add", "remove", "move", "set", "duplicate", "target", "folder"],
            desc: "op=add(kind=video|audio|subtitle, name?, index?) ; remove(track) ; move(track, index), `labels` say what tracks were and are called ; duplicate(track | tracks) with its clips, beside it ; set(track, values:{name, locked, position_lock, muted, solo, sync_lock, target, auto_select, height, label}; track=master: muted). position_lock: its clips stay where they are (no move, trim or delete; grades, effects, levels go on; of all tracks: param_set timeline:<id>). auto_select: paste, marks and navigation look at the track. target(track, source: V1|A1|A2...|none): the track of a source that lands there; as soon as one is given, tracks of sources without a destination are not placed. folder(tracks?, folder?=folder:12|name|none, name?, closed?) puts tracks into a new folder, into that one, or (none) out of theirs; a closed one shows its tracks as thin lanes; it is gone with its last track; alone it changes the folder.",
            schema: || obj(json!({"track": st("V1/A1/S1 or id."), "tracks": strs("duplicate, folder: several; what ducks under one of them ducks under its copy."), "folder": st("folder: folder:12, its name, or none."), "closed": boolean("folder: its tracks are thin lanes."), "kind": en(&["video", "audio", "subtitle"], "Kind."), "name": st("Name."), "index": int("Position (0 = bottom)."), "values": free("Properties."), "source": st("op=target: V1, A1, A2 …, none."), "timeline": tl_s()})), run: track }.into(),
        D { name: "marker", title: "Markers", zh: "标记", core: false, ro: false, destr: true, idem: false, ops: super::markers::OPS, desc: super::markers::DESC, schema: super::markers::schema, run: super::markers::run }.into(),
        D { name: "speed", title: "Speed and retiming", zh: "变速", core: false, ro: false, destr: false, idem: true, ops: everyday::retime::OPS, desc: everyday::retime::DESC, schema: everyday::retime::schema, run: everyday::retime::run }.into(),
        D { name: "compound", title: "Compound and multicam", zh: "复合与多机位", core: false, ro: false, destr: false, idem: false, ops: &["create", "decompose", "multicam", "switch", "split"],
            desc: "op=create(clips, name, force?) nests clips into a compound clip; what is seen and heard stays the same: settings of several tracks (mute, solo, fader, effects, ducking, hidden, subtitles' style) go inside, those of one stay outside, transitions at its edges stay there; what cannot is refused with the reasons ; decompose(clip) puts the clips back on tracks of their settings ; multicam(media, offsets seconds on a common clock, name) creates a multicam timeline ; switch(clip, at, angle, cut=true) ; split(clips?, name?) gives compound and multicam clips (without: all of the timeline) copies of the timelines they show, also of those inside, where others show them too: a copy of a timeline shows the same compounds as the first.",
            schema: || obj(json!({"clips": clips_s(), "clip": st("Clip."), "name": st("Name."), "force": boolean("create: also when it looks or sounds different (said in `differs`)."), "media": strs("Media ids."), "offsets": nums("Start of each media on the common clock, seconds."), "at": time_s(), "angle": int("Angle index from 0."), "cut": boolean("Cut at the time (default true)."), "timeline": tl_s()})), run: compound }.into(),
        D { name: "select", title: "Resolve selection", zh: "选择解析", core: true, ro: true, destr: false, idem: true, ops: &[],
            desc: "Resolve selectors, or phrases that only this tool reads (\"V2 last clip\", \"all drone shots\", \"clips > 5 s\", \"under the playhead\"), to clip ids, without changing anything; explain: every term, how many clips it left of how many, and what a phrase was read as. Edit points and clips by direction: nearest edit or clip (at: default playhead; target tracks, where there are none all that are not locked), or edits [{clip, edge}] or clips to go on from; A range of time (from, to, tracks; none: all that are not locked; everything from a place on: to=end): what lies in it and which part; edit takes it too. dir moves them across edits (left, right) and tracks (up, down), kind takes one side of an edit (in = what follows, out = what comes before), av its picture, its sound or both with the linked clips. Answers edits as trim takes them.",
            schema: || obj(json!({"clips": clips_s(), "nearest": en(&["edit", "clip"], "What is nearest to at."), "at": time_s(), "edits": objs("Edit points to go on from: {clip, edge}."), "from": time_s(), "to": time_s(), "tracks": strs("V1, A1..."), "dir": en(&ed::Toward::IDS, "Where to go."), "kind": st("Side of an edit: in, out, both."), "av": en(&ed::EditMedium::IDS, "Of an edit."), "timeline": tl_s()})), run: select }.into(),
    ]
}
/// What a selector names. Finding nothing is an answer here, and says which of them it was.
fn select(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let s = app.seq(a)?;
    if ["nearest", "edits", "dir", "kind", "av"].iter().any(|k| a.get(k).is_some()) {
        return beside(app, a, &s);
    }
    if a.get("from").is_some() || a.get("to").is_some() || a.get("tracks").is_some() {
        return in_range(app, a, &s);
    }
    ensure!(a.get("clips").is_some(), "select needs clips (selectors or phrases), nearest (edit or clip), edits ([{{clip, edge}}]) or a range (from, to)");
    let (v, none, why) = a.clips_told("clips", app, &s)?;
    // (one walk over the timeline for all of them)
    let wanted: std::collections::HashSet<Id> = v.iter().copied().collect();
    let found: std::collections::HashMap<Id, (&TrackRef, &ClipRef)> = s.tracks().flat_map(|t| t.clips.iter().map(move |c| (t, c))).filter(|x| wanted.contains(&x.1.id)).map(|x| (x.1.id, x)).collect();
    let mut o = json!({"count": v.len(), "clips": v.iter().filter_map(|i| found.get(i)).map(|(t, c)| line(&s, t, c)).collect::<Vec<_>>()});
    if !why.is_empty() {
        o["explain"] = json!(why)
    }
    if !none.is_empty() {
        let n = s.tracks().map(|t| t.clips.len()).sum::<usize>();
        o["matched_nothing"] = json!(none);
        o["there"] = json!(format!("{n} clips in '{}'", s.name));
    }
    Ok(o.into())
}
fn few_ids(v: &[Id]) -> String {
    let more = if v.len() > 4 { format!(" and {} more", v.len() - 4) } else { String::new() };
    format!("{}{more}", v.iter().take(4).map(|i| cid(*i)).collect::<Vec<_>>().join(", "))
}
/// What lies in a stretch of time on some tracks (none = all that are not locked), and which part of it.
fn in_range(app: &App, a: &Args, s: &Sequence) -> Result<Out> {
    ensure!(a.get("clips").is_none(), "clips or a range (from, to, tracks), not both");
    let (f, t) = crate::there::range(app, a, s)?;
    let (f, t) = (f.context("a range needs 'from'")?, t.context("a range needs 'to'")?);
    let (f, t) = (s.rate.snap(f), s.rate.snap(t));
    ensure!(t > f, "'to' must be after 'from'");
    let on = a.tracks("tracks", s)?;
    let (mut out, mut clips) = (vec![], vec![]);
    for k in s.tracks().filter(|k| if on.is_empty() { !s.fixed(k) } else { on.contains(&k.id) }) {
        for c in k.clips.iter().filter(|c| c.start < t && c.end() > f) {
            clips.push(cid(c.id));
            let mut l = json!({"clip": line(s, k, c), "track": s.track_label(k.id), "from": time_json(s, c.start.max(f)), "to": time_json(s, c.end().min(t))});
            if c.start >= f && c.end() <= t {
                l["whole"] = json!(true)
            }
            out.push(l)
        }
    }
    Ok(json!({"count": out.len(), "clips": clips, "range": out}).into())
}
/// Edit points and clips by direction.
fn beside(app: &App, a: &Args, s: &Sequence) -> Result<Out> {
    let given = ["nearest", "edits", "clips"].iter().filter(|k| a.get(k).is_some()).count();
    ensure!(given == 1, "where from? Give one of nearest (edit or clip), edits ([{{clip, edge}}]) and clips");
    let word = |k: &str, l: &[&str]| -> Result<Option<String>> {
        let v = a.str(k).map(str::to_string);
        ensure!(v.as_deref().is_none_or(|v| l.contains(&v)), "{k} is one of {}, not '{}'", l.join(", "), v.as_deref().unwrap_or(""));
        Ok(v)
    };
    let near = word("nearest", &["edit", "clip"])?;
    let dir = word("dir", &ed::Toward::IDS)?.and_then(|d| ed::Toward::of(&d));
    let side = word("kind", &ed::EditSide::IDS)?.and_then(|d| ed::EditSide::of(&d));
    let media = word("av", &ed::EditMedium::IDS)?.and_then(|d| ed::EditMedium::of(&d));
    let at = || -> Result<Time> {
        let t = a.time("at", app, s)?.unwrap_or_else(|| app.playhead(s));
        ensure!(t <= s.duration() || a.get("at").is_none(), "{} is beyond the end of '{}' ({})", tc(s, t), s.name, tc(s, s.duration()));
        Ok(t)
    };
    let any = s.tracks().any(|t| t.target && !t.locked);
    let counts = |t: &Track| !any || t.target;
    if a.get("clips").is_some() || near.as_deref() == Some("clip") {
        ensure!(side.is_none() && media.is_none(), "kind and av are of edits: a clip is all of it");
        let from = match near {
            Some(_) => vec![ed::nearest_clip(s, at()?, &counts).with_context(|| format!("there is no clip on these tracks of '{}'", s.name))?],
            None => a.need_clips("clips", app, s)?,
        };
        let v = dir.map_or(from.clone(), |d| ed::clips_beside(s, &from, d));
        return Ok(json!({"chosen": v.iter().map(|c| cid(*c)).collect::<Vec<_>>(), "clips": v.iter().filter_map(|i| s.find(*i)).map(|(t, _, c)| line(s, t, c)).collect::<Vec<_>>()}).into());
    }
    let mut v: Vec<ed::EdgeAt> = match near {
        Some(_) => ed::nearest_edit(s, at()?, &counts).with_context(|| format!("there is no edit on these tracks of '{}'", s.name))?.edges(ed::EditSide::Both),
        None => super::takes::edges(app, a, s)?.into_iter().map(|(c, head)| (c, !head)).collect(),
    };
    if let Some(d) = dir {
        v = ed::edges_beside(s, &v, d)
    }
    if let Some(k) = side {
        v = ed::edges_on(s, &v, k)
    }
    if let Some(m) = media {
        v = ed::edges_of(s, &v, m)
    }
    let points: Vec<Value> = ed::by_point(s, &v)
        .iter()
        .map(|(p, _)| json!({"track": s.track_label(p.track), "at": time_json(s, p.t), "left": p.left.map(cid), "right": p.right.map(cid)}))
        .collect();
    Ok(json!({"edits": v.iter().map(|(c, tail)| json!({"clip": cid(*c), "edge": if *tail { "tail" } else { "head" }})).collect::<Vec<_>>(), "points": points}).into())
}
/// Undo steps of key repeats join while the same edit of the same things goes on.
pub(super) fn merge_key(a: &Args, what: &str) -> String {
    if a.bool("merge") == Some(true) { format!("{what}:{}", a.str("edge").unwrap_or("")) } else { String::new() }
}
pub(super) fn label_of(v: &str) -> Result<LabelColor> {
    serde_json::from_value(json!(v.to_ascii_lowercase())).with_context(|| format!("unknown label color '{v}'"))
}
fn named_timeline(p: &Project, name: &str) -> Result<SequenceRef> {
    // (a timeline that is not read yet is called so only when its text says it, as this version writes it: the others are not read for it)
    let said = format!("\"name\": {}", serde_json::to_string(name)?);
    let words = [said.as_str()];
    let v: Vec<&SequenceRef> = p.sequences.having(&words).filter(|s| s.name == name).collect();
    match v[..] {
        [s] => Ok(s.clone()),
        [] => bail!("no timeline named '{name}'. Timelines: {}", timelines(p)),
        _ => bail!("{} timelines are named '{name}': {}; name one by its id", v.len(), v.iter().map(|s| format!("timeline:{}", s.id)).collect::<Vec<_>>().join(", ")),
    }
}
/// What a timeline has of its own, by the words of `param_set`.
fn settings(app: &App, c: &Ctx, a: &Args, s: &Sequence) -> Result<Out> {
    use super::objects;
    let addr = format!("timeline:{}", s.id);
    let mut o = json!({});
    if let Some(v) = a.get("values") {
        let m = v.as_object().context("values must be an object, {scaling: \"fill\"}")?;
        if let Some(k) = m.keys().find(|k| !objects::OF_TIMELINE.contains(&k.as_str())) {
            bail!("unknown setting '{k}' of a timeline. Valid: {}", objects::OF_TIMELINE.join(", "))
        }
        let mut args = json!({"target": addr, "values": v});
        for k in ["label", "dry_run", "expect_rev"] {
            if let Some(x) = a.get(k) {
                args[k] = x.clone()
            }
        }
        o = app.call(c, "param_set", args)?.json;
    }
    let p = app.project();
    let t = super::params::Target::Timeline(s.id);
    let (mut all, mut own) = (json!({}), vec![]);
    for id in objects::OF_TIMELINE {
        let Some(d) = objects::timeline().def(id) else { continue };
        let v = objects::get(&p, p.seq(s.id).map(|s| &**s), &t, id).unwrap_or_default();
        if v != objects::default_of(&p, &t, d) {
            own.push(id)
        }
        all[id] = v
    }
    o["timeline"] = json!(addr);
    o["settings"] = all;
    o["own"] = json!(own);
    Ok(o.into())
}
/// The tracks of pictures put in order; what is seen stays the same.
fn cleanup(app: &App, a: &Args, s: &SequenceRef) -> Result<Out> {
    let arrange = a.str("arrange").map_or(Some(ed::Arrange::Stay), ed::Arrange::parse).context("arrange is lowest, compact or by_type")?;
    let clips = if a.get("clips").is_some() { a.need_clips("clips", app, s)? } else { vec![] };
    let clips: Vec<Id> = clips.into_iter().filter(|c| s.find(*c).is_none_or(|f| f.0.kind == TrackKind::Video)).collect();
    ensure!(a.get("clips").is_none() || !clips.is_empty(), "none of these clips is a picture: tracks of pictures are put in order");
    ensure!(clips.is_empty() || arrange != ed::Arrange::Stay, "arrange is required with clips: lowest, compact or by_type");
    let what = ed::Cleanup { arrange, remove_empty: a.bool("remove_empty").unwrap_or(true), clips: &clips };
    let (o, info) = app.mutate(a, "Clean up tracks", |p| ed::clean_up(p, s.id, &what))?;
    let p = app.project();
    let now = p.seq(s.id).unwrap_or(s);
    let label = |id: &Id| now.track_label(*id);
    Ok(with(info, json!({"moved": o.moved.iter().map(|c| cid(*c)).collect::<Vec<_>>(), "made": o.made.iter().map(label).collect::<Vec<_>>(), "removed": o.removed.iter().map(|r| &r.1).collect::<Vec<_>>(), "kept_empty": o.kept.iter().map(label).collect::<Vec<_>>()})).into())
}
/// Lines of one's own to lay things on.
fn guides(app: &App, a: &Args, s: &SequenceRef) -> Result<Out> {
    let Some(v) = a.get("guides") else { return Ok(json!({"guides": s.guides}).into()) };
    let mut v = v.clone();
    for (n, g) in v.as_array_mut().into_iter().flatten().enumerate() {
        *g = crate::check::members(&format!("guides[{n}]"), json!({"upright": {"type": "boolean"}, "at": {"type": "number"}, "color": {"type": "string"}, "locked": {"type": "boolean"}}), g)?;
    }
    let list: Vec<pn_model::drawn::Guide> = serde_json::from_value(v).map_err(|e| anyhow!("guides cannot be read: {e}; e.g. [{{\"upright\": true, \"at\": 0.25}}] (at: a part of the frame)"))?;
    if let Some(g) = list.iter().find(|g| !g.sound()) {
        bail!("a guide is at {}: a part of the frame, -1 to 2", g.at)
    }
    let most = pn_model::drawn::MAX_GUIDES;
    ensure!(list.len() <= most, "a timeline has at most {most} guides, not {}", list.len());
    let (_, info) = app.mutate(a, "Guides", |p| {
        p.seq_mut(s.id)?.guides = list.clone();
        Ok(())
    })?;
    Ok(with(info, json!({"guides": list})).into())
}
/// The settings that a new timeline is made with.
fn begin_with(app: &App, p: &mut Project, id: Id, a: &Args) -> Result<()> {
    use super::objects;
    let Some(v) = a.get("values") else { return Ok(()) };
    let m = v.as_object().context("values must be an object, {start_timecode: \"01:00:00:00\"}")?;
    if let Some(k) = m.keys().find(|k| !objects::OF_TIMELINE.contains(&k.as_str())) {
        bail!("unknown setting '{k}' of a timeline. Valid: {}", objects::OF_TIMELINE.join(", "))
    }
    if let Some(k) = ["rate", "size"].iter().find(|k| m.contains_key(**k) && a.get(k).is_some()) {
        bail!("{k} is given twice, as an argument and in values")
    }
    let t = super::params::Target::Timeline(id);
    // a timecode is read at the rate that the timeline gets
    for k in objects::OF_TIMELINE.into_iter().filter(|k| m.contains_key(*k)) {
        let d = objects::timeline().def(k).context("no such setting")?;
        objects::set(app, p, id, &t, d, &m[k], None)?
    }
    Ok(())
}
fn timeline(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let op = a.op();
    // a timeline that was named has to be there; none at all is fine before the first one is made
    let named = a.get("timeline").is_some() && !matches!(op, "create" | "from_media");
    // (one that is deleted goes without being read)
    let gone = op == "delete" && named;
    let cur = match op {
        // the one that is active already is nothing to ask for
        "activate" if !named => Some(named_timeline(&p0, a.str("name").context("activate needs a timeline: its id (timeline:3) or its name")?)?),
        _ if gone => None,
        _ if named => Some(app.seq(a)?),
        _ => app.seq(a).ok(),
    };
    let cur_id = if gone { Some(app.seq_id(a)?) } else { cur.as_ref().map(|s| s.id) };
    ensure!(
        op != "delete" || named || p0.sequences.len() < 2,
        "timeline is required for op=delete where there are several: {}. Nothing was deleted",
        p0.sequences.glances().map(|s| format!("{} (timeline:{}{})", s.name, s.id, if s.id == p0.active_sequence { ", open" } else { "" })).collect::<Vec<_>>().join(", ")
    );
    if op == "settings" {
        let s = cur.context("there is no timeline yet")?;
        return settings(app, c, a, &s);
    }
    if op == "guides" {
        return guides(app, a, &cur.context("there is no timeline yet")?);
    }
    if op == "cleanup" {
        return cleanup(app, a, &cur.context("there is no timeline yet")?);
    }
    if op == "merge" {
        return super::everyday::versus::merge(app, a, &cur.context("there is no timeline yet")?);
    }
    // None: stays as it is; an empty string clears one end
    let mark = |k: &str, s: &Sequence| -> Result<Option<Option<Time>>> {
        Ok(if a.str(k) == Some("") { Some(None) } else { a.time(k, app, s)?.map(|t| Some(s.rate.snap(t))) })
    };
    let (in_, out_) = match (&cur, op) {
        (Some(s), "set_range") => (mark("in", s)?, mark("out", s)?),
        _ => (None, None),
    };
    // (names at a glance: no timeline is read for them)
    let told = |p: &Project, id: Id| {
        let names: Vec<(Id, String)> = p.sequences.glances().map(|g| (g.id, g.name)).collect();
        crate::reasons::namesakes("timeline", id, names.iter().map(|(i, n)| (*i, n.as_str())))
    };
    let sound = match (&cur, op) {
        (Some(s), "set_range") => (mark("sound_in", s)?, mark("sound_out", s)?),
        _ => (None, None),
    };
    let (r, info) = app.mutate(a, &format!("Timeline: {op}"), |p| {
        let sid = || cur_id.context("no timeline");
        Ok(match op {
            "create" => {
                let r = match a.str("rate") {
                    Some(r) => crate::reasons::frame_rate(r, "rate")?,
                    None => p0.default_rate,
                };
                // (the size is in the pixels that new timelines have)
                let aspect = p0.default_pixels.map_or((1, 1), |x| (x.num, x.den));
                let (pixels, w, h) = match a.get("size").map(super::project::size_of).transpose()? {
                    Some((w, h)) => {
                        let (pixels, seen) = pn_model::pixels::Pixels::new(w, aspect)?;
                        (pixels, seen, h)
                    }
                    None => (p0.default_pixels, p0.default_w, p0.default_h),
                };
                let id = ed::new_sequence(
                    p,
                    a.str("name").unwrap_or(&format!("Timeline {}", p0.sequences.len() + 1)),
                    r,
                    w,
                    h,
                    a.u32("video_tracks").unwrap_or(2) as usize,
                    a.u32("audio_tracks").unwrap_or(2) as usize,
                )?;
                p.active_sequence = id;
                p.seq_mut(id)?.pixels = pixels;
                p.seq_mut(id)?.auto = a.get("rate").is_none() && a.get("size").is_none() && !p0.default_chosen;
                begin_with(app, p, id, a)?;
                told(p, id);
                json!({"timeline": format!("timeline:{id}")})
            }
            "from_media" => {
                let m: Vec<Id> = a.ids("media", "media")?;
                ensure!(!m.is_empty(), "media is required");
                let id = ed::sequence_from_media(p, &m, a.str("name").unwrap_or("Timeline"))?;
                let marked: Vec<String> = m.iter().filter_map(|i| p.media.get(i)).filter(|m| m.mark_in.is_some() || m.mark_out.is_some()).map(|m| format!("media:{} {}", m.id, m.name)).collect();
                if !marked.is_empty() && pn_model::actor() != "person" {
                    value::warn(format!("{} in and out marks, which this does not use: each clip is the whole of its media (place uses them): {}", if marked.len() == 1 { "1 media has" } else { "some media have" }, marked.iter().take(12).cloned().collect::<Vec<_>>().join(", ")))
                }
                p.active_sequence = id;
                told(p, id);
                json!({"timeline": format!("timeline:{id}")})
            }
            "activate" => {
                p.active_sequence = sid()?;
                Value::Null
            }
            "rename" => {
                let n = a.need("name")?.to_string();
                ensure!(!n.trim().is_empty(), "a timeline needs a name");
                p.seq_mut(sid()?)?.name = n;
                told(p, sid()?);
                Value::Null
            }
            "duplicate" => {
                let from = sid()?;
                let name = match a.str("name") {
                    Some(n) => n.to_string(),
                    None => super::media::timeline_copy_name(p, &p.seq(from).with_context(|| format!("no timeline with id {from}"))?.name),
                };
                let id = ed::duplicate_sequence(p, from, &name)?;
                told(p, id);
                json!({"timeline": format!("timeline:{id}"), "activated": false})
            }
            "delete" => {
                let id = sid()?;
                // (of timelines that are not read, those whose text names it as what a clip shows)
                let used: Vec<String> = p
                    .sequences
                    .naming("sequence", id)
                    .filter(|s| s.tracks().any(|t| t.clips.iter().any(|c| c.sequence == id)))
                    .map(|s| s.name.clone())
                    .collect();
                ensure!(used.is_empty(), "nested in {}", used.join(", "));
                let jobs: Vec<String> = p.queue.iter().filter(|j| pn_engine::job::sequence(p, j).is_some_and(|s| s.id == id)).map(|j| format!("job:{}", j.id)).collect();
                if !jobs.is_empty() && pn_model::actor() != "person" {
                    value::warn(format!("{} of the queue {} of it and cannot be rendered without it: render(op=remove) or render(op=set, job=..., timeline=...)", jobs.join(", "), if jobs.len() == 1 { "is" } else { "are" }))
                }
                // (its name at a glance: it goes without being read)
                let name = p.sequences.glance(&id).map_or(String::new(), |g| g.name);
                p.sequences.forget(&id);
                let mut o = json!({"deleted": {"timeline": format!("timeline:{id}"), "name": name}});
                if p.active_sequence == id {
                    p.active_sequence = p.sequences.keys().next().copied().unwrap_or(0);
                    // which one is open in its place is said
                    o["active"] = p.active().map_or(Value::Null, |s| json!({"timeline": format!("timeline:{}", s.id), "name": s.name}));
                }
                o
            }
            "set_range" => {
                let s = p.seq_mut(sid()?)?;
                let (i, o) = (in_.unwrap_or(s.mark_in), out_.unwrap_or(s.mark_out));
                if let (Some(i), Some(o)) = (i, o) {
                    ensure!(o > i, "out must be after in (in {:.3} s, out {:.3} s); give both, or \"\" for one to clear it", i.secs(), o.secs())
                }
                let (x, y) = (sound.0.unwrap_or(s.sound_in), sound.1.unwrap_or(s.sound_out));
                if let (Some(x), Some(y)) = (x, y) {
                    ensure!(y > x, "sound_out must be after sound_in (in {:.3} s, out {:.3} s); give both, or \"\" for one to clear it", x.secs(), y.secs())
                }
                (s.mark_in, s.mark_out, s.sound_in, s.sound_out) = (i, o, x, y);
                Value::Null
            }
            _ => {
                let s = p.seq_mut(sid()?)?;
                (s.mark_in, s.mark_out, s.sound_in, s.sound_out) = (None, None, None, None);
                Value::Null
            }
        })
    })?;
    if matches!(op, "create" | "from_media" | "activate") && a.bool("dry_run") != Some(true) {
        app.engine.playback.set_sequence(app.project().active_sequence)
    }
    Ok(with(info, r).into())
}
fn line(s: &Sequence, t: &Track, c: &Clip) -> String {
    line_on(s, &s.track_label(t.id), c)
}
/// The same for a clip of a track whose label is known: a listing has hundreds of them. Written in one go.
fn line_on(s: &Sequence, label: &str, c: &Clip) -> String {
    use std::fmt::Write;
    let f = |x| s.rate.to_frame_round(x);
    let mut o = String::with_capacity(160);
    let _ = write!(o, "{label} clip:{} ", c.id);
    crate::args::span_into(&mut o, s, c);
    o.push(' ');
    o += &tc(s, c.start);
    o.push(' ');
    o += &c.name;
    let _ = match c.kind {
        ClipKind::Media => write!(o, " | media:{} src {:.3}-{:.3}s", c.media, c.src_in.secs(), (c.src_in + c.source_span()).secs()),
        ClipKind::Compound | ClipKind::Multicam => write!(o, " | timeline:{}", c.sequence),
        ClipKind::Generator => write!(o, " | generator {}", c.generator),
        k => write!(o, " | {}", serde_json::to_value(k).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()),
    };
    if c.kind == ClipKind::Title {
        let _ = write!(o, " \"{}\"", c.gen_params.text("text").replace('\n', " / "));
    }
    if c.speed != 1.0 || c.reverse {
        let _ = write!(o, " speed {}{}", if c.reverse { "-" } else { "" }, c.speed);
    }
    if !c.remap.is_empty() {
        o += " ramp"
    }
    if c.freeze {
        o += " freeze"
    }
    if let Some(g) = &c.grade {
        let _ = write!(o, " grade:{}n", g.nodes.len());
    }
    for (what, list) in [(" fx:", &c.fx), (" afx:", &c.afx)] {
        for (i, x) in list.iter().enumerate() {
            o += if i == 0 { what } else { "+" };
            o += &x.kind
        }
    }
    if let Some(h) = &c.head {
        let _ = write!(o, " in:{}({}f)", h.kind, f(h.dur));
    }
    if let Some(h) = &c.tail {
        let _ = write!(o, " out:{}({}f)", h.kind, f(h.dur));
    }
    if c.fade_in.0 > 0 || c.fade_out.0 > 0 {
        // (of one that a cut fell into: "5 of 24")
        let of = |t: Time, x: Beyond, all: Time| if x == Beyond::default() { f(t).to_string() } else { format!("{} of {}", f(t), f(all)) };
        let _ = write!(o, " fade {}/{}f", of(c.fade_in, c.fade_in_part, c.fade_in_run().1), of(c.fade_out, c.fade_out_part, c.fade_out_run().1));
    }
    if c.link != 0 {
        let _ = write!(o, " link:{}", c.link);
    }
    if !c.enabled {
        o += " DISABLED"
    }
    o
}
fn timeline_get(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let s = app.seq(a)?;
    if a.str("format") == Some("summary") {
        return Ok(super::story::summary::timeline(&app.project(), &s).into());
    }
    let (from, to) = crate::there::range(app, a, &s)?;
    let tracks = a.tracks("tracks", &s)?;
    let only = a.clips("clips", app, &s)?;
    let full = a.str("format") == Some("full");
    let limit = a.i64("limit").unwrap_or(300) as usize;
    let mut n = 0;
    let mut total = 0;
    let mut out_tracks = vec![];
    let (p, mut health) = (app.project(), vec![]);
    // a few clips are found, not looked for among all of them
    let found: Option<Vec<(Id, usize)>> = (1..=16).contains(&only.len()).then(|| {
        let mut v: Vec<(Id, usize)> = only.iter().filter_map(|i| s.find(*i)).map(|f| (f.0.id, f.1)).collect();
        v.sort_unstable();
        v.dedup();
        v
    });
    for t in s.video.iter().rev().chain(&s.audio).chain(&s.subs) {
        if !tracks.is_empty() && !tracks.contains(&t.id) {
            continue;
        }
        let mut clips = vec![];
        let (label, video) = (s.track_label(t.id), s.video.iter().any(|v| v.id == t.id));
        let here: Vec<&ClipRef> = match &found {
            Some(v) => v.iter().filter(|f| f.0 == t.id).map(|f| &t.clips[f.1]).collect(),
            None => t.clips.iter().collect(),
        };
        for c in here {
            if (found.is_none() && !only.is_empty() && !only.contains(&c.id)) || from.is_some_and(|f| c.end() <= f) || to.is_some_and(|x| c.start >= x) {
                continue;
            }
            total += 1;
            if n >= limit {
                continue;
            }
            n += 1;
            let at = |x: &Time| tc(&s, *x);
            // of a compound: what is wrong inside of it
            let mut inner = vec![];
            pn_engine::reached::used_inside(&p, c, t.kind, &mut |u| {
                if let Some(h) = app.engine.clip_health(&p, u.clip, u.video).filter(|_| inner.len() < 20) {
                    inner.push(json!({"clip": cid(c.id), "inside": format!("{} {}", cid(u.clip.id), u.clip.name), "state": h.state, "why": h.text, "at": at(&u.at)}))
                }
            });
            health.extend(inner);
            if let Some(h) = app.engine.clip_health(&p, c, video) {
                health.push(json!({"clip": cid(c.id), "state": h.state, "why": h.text, "from_to": h.ranges.iter().map(|r| [at(&r.0), at(&r.1)]).collect::<Vec<_>>()}));
            }
            clips.push(if full {
                let mut v = serde_json::to_value(&**c)?;
                v["id"] = json!(cid(c.id));
                v["f"] = json!([s.rate.to_frame_round(c.start), s.rate.to_frame_round(c.end())]);
                v["start_tc"] = json!(tc(&s, c.start));
                v["video"] = c.video.to_view(schemas::clip_video(), None);
                v["audio"] = c.audio.to_view(schemas::clip_audio(), None);
                v
            } else {
                Value::String(line_on(&s, &label, c))
            });
        }
        if clips.is_empty() && (!only.is_empty()) {
            continue;
        }
        let mut o = json!({"track": label, "id": t.id, "clips": clips});
        if !t.name.is_empty() && t.name != label {
            o["name"] = json!(t.name)
        }
        for (k, v) in [("locked", t.locked), ("position_lock", t.position_lock), ("muted", t.muted), ("solo", t.solo)] {
            if v {
                o[k] = json!(true)
            }
        }
        for (k, v) in [("sync_lock", t.sync_lock), ("target", t.target), ("auto_select", t.auto_select)] {
            if !v {
                o[k] = json!(false)
            }
        }
        if t.source != 0 {
            o["source"] = json!(super::patch::name(t.kind, t.source))
        }
        if let Some(f) = s.folder(t.folder) {
            o["folder"] = json!(f.name)
        }
        if t.feed.layer_of != 0 {
            o["layer_of"] = json!(s.track_label(t.feed.layer_of))
        }
        if t.kind == TrackKind::Audio && !t.audio.is_empty() {
            let v = t.audio.to_view(schemas::track_audio(), None);
            let ducks = !t.audio.is_default("duck_on");
            for k in ["volume", "pan", "duck_on", "duck_source", "gate_key", "comp_key"] {
                if !t.audio.is_default(k) || k == "duck_source" && ducks {
                    let x = if v[k].is_null() { if k == "duck_source" { json!("none") } else { json!(t.audio.float(schemas::track_audio(), k, Time::ZERO)) } } else { v[k].clone() };
                    o[k] = crate::value::shown(&s, k, x)
                }
            }
        }
        if t.label != LabelColor::None {
            o["label"] = json!(t.label)
        }
        // what an AI did to it, by whom (ai-provenance)
        if !t.by_ai.is_empty() {
            o["by_ai"] = json!(t.by_ai)
        }
        out_tracks.push(o);
    }
    let mut o = json!({"timeline": format!("timeline:{}", s.id), "name": s.name, "rate": s.rate, "size": [s.width, s.height], "frames": s.frame_count(), "duration": time_json(&s, s.duration()), "playhead": time_json(&s, app.playhead(&s)), "rev": app.engine.doc.revision(), "tracks": out_tracks});
    if s.position_lock {
        o["position_lock"] = json!(true)
    }
    if !s.by_ai.is_empty() {
        o["by_ai"] = json!(s.by_ai)
    }
    if let Some(c) = &s.came {
        o["came_from"] = json!(c)
    }
    if let Some(d) = &s.dolby {
        o["dolby_metadata"] = json!(d.name)
    }
    if let Some(x) = s.pixels {
        (o["size"], o["pixel_aspect"], o["seen"]) = (json!(s.stored()), json!(x.name()), json!([s.width, s.height]))
    }
    let shown = crate::shared::users_json(&crate::shared::showing(&app.project(), s.id));
    if !shown.is_empty() {
        o["shown_in"] = json!(shown)
    }
    if !health.is_empty() {
        // as far as their frames were used
        o["damaged_media"] = json!(health)
    }
    if total > n {
        o["truncated"] = json!(format!("{n} of {total} clips; narrow with from/to/tracks or raise limit"))
    }
    let marks = ed::markers(&s);
    if !marks.is_empty() {
        let one = |m: &ed::MarkerAt| {
            // (made as large as it becomes: there are hundreds)
            let mut v = serde_json::Map::with_capacity(6);
            let mut put = |k: &str, x: Value| v.insert(k.into(), x);
            put("id", m.marker.id.into());
            put("at", tc(&s, m.t).into());
            put("s", json!(m.t.secs()));
            put("name", m.marker.name.as_str().into());
            put("note", m.marker.note.as_str().into());
            if let Some(c) = m.clip {
                put("clip", cid(c.id).into());
            }
            Value::Object(v)
        };
        o["markers"] = json!(marks.iter().map(one).collect::<Vec<_>>())
    }
    if let Some(i) = s.mark_in {
        o["in"] = time_json(&s, i)
    }
    if let Some(i) = s.mark_out {
        o["out"] = time_json(&s, i)
    }
    for (k, t) in [("sound_in", s.sound_in), ("sound_out", s.sound_out)] {
        if let Some(t) = t {
            o[k] = time_json(&s, t)
        }
    }
    match a.str("events") {
        Some("gaps") => {
            let mut g = vec![];
            // without a choice: what shows as black
            for t in s.tracks().filter(|t| if tracks.is_empty() { t.kind == TrackKind::Video } else { tracks.contains(&t.id) }) {
                let mut last = Time::ZERO;
                for c in &t.clips {
                    if c.start > last {
                        g.push(json!({"track": s.track_label(t.id), "from": time_json(&s, last), "to": time_json(&s, c.start)}))
                    }
                    last = c.end()
                }
            }
            o["gaps"] = json!(g)
        }
        Some("cuts") if tracks.is_empty() => o["cuts"] = json!(ed::edit_points(&s).iter().map(|t| s.rate.to_frame_round(*t)).collect::<Vec<_>>()),
        Some("cuts") => {
            let on = s.tracks().filter(|t| tracks.contains(&t.id)).flat_map(|t| &t.clips);
            let v: std::collections::BTreeSet<i64> = on.flat_map(|c| [c.start, c.end()]).map(|t| s.rate.to_frame_round(t)).collect();
            o["cuts"] = json!(v)
        }
        Some("source") => {
            use crate::strip::{Filter, Order, recorded, shots};
            let here = |c: &Clip, t: &Track| {
                (tracks.is_empty() || tracks.contains(&t.id)) && (only.is_empty() && a.get("clips").is_none() || only.contains(&c.id)) && !from.is_some_and(|f| c.end() <= f) && !to.is_some_and(|x| c.start >= x)
            };
            let (v, _) = shots(&p, &s, &Filter::All, Order::Source);
            let list = v.iter().filter(|x| here(&x.clip, &s.video[x.track])).take(limit);
            o["source_order"] = json!(list.map(|x| json!({"clip": cid(x.clip.id), "number": x.number, "name": x.clip.name, "camera": crate::strip::camera(&p, &x.clip), "source_s": recorded(&p, &x.clip).map(|t| (t * 1e3).round() / 1e3)})).collect::<Vec<_>>());
        }
        _ => {}
    }
    Ok(o.into())
}
pub(super) fn spec(app: &App, v: &Value, seq: &Sequence) -> Result<SourceSpec> {
    let short = v.as_str().map(|s| match s.strip_prefix("timeline:").and_then(|i| i.parse::<Id>().ok()) {
        // the clips between its in and out, as they are
        Some(i) => {
            let p = app.project();
            let q = p.seq(i);
            // (a multicam is one clip of which the angles are switched)
            let mut x = if q.is_some_and(|q| q.multicam) { json!({"kind": "multicam", "timeline": v}) } else { json!({"kind": "timeline", "timeline": v, "decompose": true}) };
            for (k, t) in [("in", q.and_then(|q| q.mark_in)), ("out", q.and_then(|q| q.mark_out))] {
                if let Some(t) = t {
                    x[k] = json!(t.secs())
                }
            }
            x
        }
        None => json!({"media": v}),
    });
    let a = Args::new(short.unwrap_or_else(|| v.clone())).context("source must be \"media:7\" or an object like {\"media\":\"media:7\",\"in\":\"2s\",\"out\":\"5s\"}")?;
    let (id, time, text, on) = (json!({"type": ["string", "integer"]}), json!({"type": ["string", "number"]}), json!({"type": "string"}), json!({"type": "boolean"}));
    let [slow, fast] = limits::SPEED;
    let props = json!({
        "media": id, "in": time, "out": time, "duration": time, "dur": time, "video": on, "audio": on, "speed": {"type": "number", "minimum": slow, "maximum": fast},
        "kind": {"type": "string", "enum": ["media", "title", "generator", "adjustment", "compound", "timeline", "multicam", "comp"]},
        "sound_in": time, "sound_out": time, "preset": text, "generator": text, "timeline": id, "comp": id, "stream": {"type": "integer", "minimum": 0, "maximum": 1000}, "sound_streams": {"type": "array", "items": {"type": "integer", "minimum": 0, "maximum": 1000}}, "decompose": on, "name": text, "text": text, "params": {"type": "object"}
    });
    let a = Args::new(crate::check::members("source", props, a.raw())?)?;
    let p = app.project();
    let mut s = SourceSpec {
        want_video: a.bool("video").unwrap_or(true),
        want_audio: a.bool("audio").unwrap_or(true),
        speed: a.f64("speed").unwrap_or(1.0),
        video_stream: a.u32("stream").unwrap_or(0),
        sound_streams: a.get("sound_streams").and_then(Value::as_array).map(|l| l.iter().filter_map(|v| Some(v.as_u64()? as u32)).collect()),
        name: a.str("name").map(Into::into),
        ..Default::default()
    };
    s.kind = match a.str("kind").unwrap_or("media") {
        "title" => ClipKind::Title,
        "generator" => ClipKind::Generator,
        "adjustment" => ClipKind::Adjustment,
        "compound" | "timeline" => ClipKind::Compound,
        "multicam" => ClipKind::Multicam,
        "comp" => ClipKind::Comp,
        "media" => ClipKind::Media,
        k => bail!("unknown source kind '{k}'"),
    };
    // what a kind has no use for is not left out without a word
    for (k, kinds) in [("text", "title"), ("preset", "title"), ("params", "title or generator"), ("generator", "generator"), ("media", "media"), ("stream", "media"), ("sound_streams", "media"), ("decompose", "timeline"), ("in", ""), ("out", "")] {
        let used = match s.kind {
            ClipKind::Title => "title",
            ClipKind::Generator => "generator",
            ClipKind::Media => "media",
            ClipKind::Compound => "timeline",
            _ => "other",
        };
        ensure!(a.get(k).is_none() || kinds.is_empty() || kinds.contains(used), "source.{k} is for a {kinds}, not for kind={}", a.str("kind").unwrap_or("media"));
    }
    if matches!(s.kind, ClipKind::Title | ClipKind::Generator | ClipKind::Adjustment) && pn_model::actor() != "person" {
        for k in ["in", "speed", "stream"] {
            ensure!(a.get(k).is_none(), "source.{k} is of media and of nested timelines; kind={} is made as long as duration says", a.str("kind").unwrap_or(""));
        }
    }
    let mut rate = seq.rate;
    match s.kind {
        ClipKind::Media => {
            s.media = match a.get("media") {
                Some(v) => match id_of(v) {
                    Some(i) if p.media.contains_key(&i) => i,
                    _ => {
                        let n = v.as_str().unwrap_or("");
                        let named: Vec<Id> = p.media.values().filter(|m| sys::same_name(&m.name, n)).map(|m| m.id).collect();
                        let like: Vec<Id> = p.media.values().filter(|m| sys::nfc(&m.name).starts_with(&*sys::nfc(n)) && !n.is_empty()).map(|m| m.id).collect();
                        match (&named[..], &like[..]) {
                            ([i], _) | ([], [i]) => *i,
                            ([], []) => bail!("no media {v}; list with media_get"),
                            (l, k) => bail!("several media are called like {v}: {}; name one by its id", if l.is_empty() { k } else { l }.iter().take(8).map(|i| format!("media:{i}")).collect::<Vec<_>>().join(", ")),
                        }
                    }
                },
                None => bail!("source.media is required"),
            };
            let m = &p.media[&s.media];
            if let Some(v) = m.info.video.first() {
                rate = v.rate
            }
            if let (Some(i), None) = (m.mark_in, a.get("in")) {
                s.src_in = Some(i)
            }
            if let (Some(o), None) = (m.mark_out, a.get("out")) {
                s.src_out = Some(o)
            }
            // the marks of the sound belong to those of the picture: both are the item's, or both are given
            if a.get("in").is_none() && a.get("out").is_none() && a.get("duration").is_none() && a.get("dur").is_none() {
                (s.sound_in, s.sound_out) = (m.sound_in, m.sound_out)
            }
        }
        ClipKind::Compound | ClipKind::Multicam => (s.sequence, s.decompose) = (a.id("timeline")?, a.bool("decompose")),
        ClipKind::Generator => {
            s.generator = a.need("generator")?.into();
            if let Some(o) = super::library::own_of("generator", &s.generator)? {
                s.generator = o.base
            }
            if let Some(kind) = super::graphics::as_source(&s.generator)? {
                s.kind = kind
            }
            super::openfx::prepare(&s.generator, pn_model::plug::Kind::Generator)?;
            ensure!(
                s.kind != ClipKind::Generator || schemas::generator(&s.generator).is_some(),
                "unknown generator '{}'. Available: {}",
                s.generator,
                schemas::GENERATORS.iter().map(|g| g.id).chain(pn_model::graphics::GRAPHICS.iter().map(|g| g.id)).collect::<Vec<_>>().join(", ")
            )
        }
        ClipKind::Title => {
            s.generator = a.str("preset").unwrap_or("basic").into();
            if let Some(o) = super::library::own_of("title", &s.generator)? {
                s.generator = o.base
            }
            ensure!(
                schemas::TITLE_PRESETS.iter().any(|t| t.id == s.generator),
                "unknown title preset '{}'. Available: {}",
                s.generator,
                schemas::TITLE_PRESETS.iter().map(|g| g.id).collect::<Vec<_>>().join(", ")
            )
        }
        ClipKind::Adjustment => {}
        ClipKind::Comp => s.comp = super::comp::comp_id(app, &a)?,
    }
    if let Some(i) = a.dur("in", rate)? {
        s.src_in = Some(i)
    }
    if let Some(o) = a.dur("out", rate)? {
        s.src_out = Some(o)
    }
    if let Some(i) = a.dur("sound_in", rate)? {
        s.sound_in = Some(i)
    }
    if let Some(o) = a.dur("sound_out", rate)? {
        s.sound_out = Some(o)
    }
    Ok(s)
}
/// `duration` (or `dur`) of a source: its length on the timeline, to the frame; the media that is used follows from it and the speed.
fn exact(v: &Value, seq: &Sequence) -> Result<Option<Time>> {
    let Ok(a) = Args::new(v.clone()) else { return Ok(None) };
    let d = match (a.dur("duration", seq.rate)?, a.dur("dur", seq.rate)?) {
        (Some(x), Some(y)) if x != y => bail!("duration and dur are the same thing: give one"),
        (x, y) => x.or(y),
    };
    ensure!(d.is_none() || a.get("in").is_none() || a.get("out").is_none(), "in, out and duration cannot all be given: leave one out");
    ensure!(d.is_none_or(|d| d.0 > 0), "duration must be longer than 0");
    Ok(d)
}
/// The timeline that the first placement into an empty project makes: rate and size of the first video (G-96), else the project defaults.
fn first_timeline(p: &mut Project, srcs: &[Value]) -> Result<Id> {
    let media = srcs.iter().find_map(|v| p.media.get(&id_of(if v.is_string() { v } else { &v["media"] })?).filter(|m| !m.info.video.is_empty()).cloned());
    let (r, w, h) = match media.as_ref().map(|m| &m.info.video[0]) {
        Some(v) if v.rate.num > 0 => ed::timeline_format(v).unwrap_or((p.default_rate, p.default_w, p.default_h)),
        _ => (p.default_rate, p.default_w, p.default_h),
    };
    let id = ed::new_sequence(p, "Timeline 1", r, w, h, 2, 2)?;
    p.active_sequence = id;
    Ok(id)
}
/// An empty timeline whose rate and size nobody chose takes them from the first footage that is placed (G-96).
fn follow_footage(p: &mut Project, sid: Id, srcs: &[Value]) -> Result<()> {
    let s = p.seq(sid).context("timeline")?;
    if !s.auto || s.tracks().any(|t| !t.clips.is_empty()) {
        return Ok(());
    }
    let footage = srcs.iter().find_map(|v| p.media.get(&id_of(if v.is_string() { v } else { &v["media"] })?).filter(|m| m.info.has_video() && !m.info.is_still()).cloned());
    let Some((r, w, h)) = footage.and_then(|m| ed::timeline_format(&m.info.video[0])) else { return Ok(()) };
    ed::resize(p, sid, w, h)?;
    let s = p.seq_mut(sid)?;
    if s.rate != r {
        super::project::retime(s, r);
        s.drop_frame = r.is_ntsc() && r.nominal() % 30 == 0
    }
    s.auto = false;
    Ok(())
}
fn place(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    match a.str("mode") {
        Some("close_up") => return super::closeup::run(app, a),
        Some("timecode_overlay") => return super::by_code::run(app, a),
        Some("synced_angle") => return super::by_code::angle(app, a),
        _ => {}
    }
    ensure!(a.get("angle").is_none(), "angle is for mode=synced_angle");
    for k in ["scale", "duration", "point"] {
        ensure!(a.get(k).is_none(), "{k} is for mode=close_up")
    }
    // a clip says where: it begins there, and what replaces it goes to its track
    if a.get("clip").is_some() {
        ensure!(!matches!(a.str("mode").unwrap_or("append"), "append" | "ripple_overwrite"), "clip says where it goes, and {} has a place of its own: leave clip out", a.str("mode").unwrap_or("append"));
    }
    let named = match a.get("clip").filter(|_| a.get("at").is_none() && a.get("range").is_none()) {
        None => {
            ensure!(a.get("clip").is_none(), "clip and at (or range) both say where it goes: give one of them");
            None
        }
        Some(_) => {
            let s = app.seq(a)?;
            let id = a.clip("clip", app, &s)?;
            let (t, _, c) = s.find(id).context("clip")?;
            let mut v = a.raw().clone();
            let f = s.rate.to_frame_round(c.start);
            v["at"] = json!(if s.rate.from_frame(f) == c.start { format!("{f}f") } else { format!("{:.9}s", c.start.secs()) });
            if a.str("mode") == Some("replace") && a.get("track").is_none() && a.get("audio_track").is_none() {
                ensure!(t.kind != TrackKind::Subtitle, "'{}' is a caption: nothing is placed on its track", c.name);
                v[if t.kind == TrackKind::Audio { "audio_track" } else { "track" }] = json!(s.track_label(t.id));
            }
            v.as_object_mut().map(|o| o.remove("clip"));
            Some(Args { within_rehearsal: a.within_rehearsal, ..Args::new(v)? })
        }
    };
    let a = named.as_ref().unwrap_or(a);
    let mut srcs: Vec<Value> = a.list("sources");
    if let Some(s) = a.get("source") {
        srcs.insert(0, s.clone())
    }
    ensure!(!srcs.is_empty(), "give source or sources");
    let fresh = app.project().sequences.is_empty() && a.get("timeline").is_none();
    let seq = if fresh {
        // arguments are read against the timeline that is going to be made; nothing is created when they are wrong
        let mut draft = (*app.project()).clone();
        let id = first_timeline(&mut draft, &srcs)?;
        draft.seq(id).cloned().context("timeline")?
    } else if app.seq(a)?.auto {
        // the same for one that takes its rate from what is placed
        let (id, mut draft) = (app.seq(a)?.id, (*app.project()).clone());
        follow_footage(&mut draft, id, &srcs)?;
        draft.seq(id).cloned().context("timeline")?
    } else {
        app.seq(a)?
    };
    let mode = match a.str("mode").unwrap_or("append") {
        "append" => PlaceMode::Append,
        "insert" | "nearest_insert" => PlaceMode::Insert,
        "overwrite" => PlaceMode::Overwrite,
        "on_top" => PlaceMode::PlaceOnTop,
        "replace" => PlaceMode::Replace,
        "fit_to_fill" => PlaceMode::FitToFill,
        _ => PlaceMode::RippleOverwrite,
    };
    let specs = srcs.iter().map(|s| Ok((spec(app, s, &seq)?, s.clone(), exact(s, &seq)?))).collect::<Result<Vec<_>>>()?;
    let mut at = a.time("at", app, &seq)?;
    let range = super::points::range(app, a, &seq)?;
    if a.str("mode") == Some("nearest_insert") && at.is_none() {
        at = Some(app.playhead(&seq))
    }
    if range.is_some() {
        ensure!(specs.len() == 1, "range is for one source: {} were given", specs.len());
        ensure!(a.get("fill").is_none() && specs[0].2.is_none(), "range says where it goes and how long it is: leave fill and duration out");
    }
    if at.is_none() && range.is_none() && !matches!(mode, PlaceMode::Append) {
        bail!("'at' is required for mode {}", a.str("mode").unwrap_or(""))
    }
    let (vt, at_) = (a.track("track", &seq)?, a.track("audio_track", &seq)?);
    // a track of sound is where the sound goes, under either name
    let (vt, at_) = match vt.filter(|t| at_.is_none() && seq.audio.iter().any(|x| x.id == *t)) {
        Some(t) => (None, Some(t)),
        None => (vt, at_),
    };
    let fill = a.dur("fill", seq.rate)?;
    let mut target = None;
    if let (Some(t), Some("nearest_insert")) = (at, a.str("mode")) {
        // the tracks that the sources are going to (of one that cannot be placed it is said below, why)
        let own = ed::lands_on(&app.project(), seq.id, specs.iter().map(|s| &s.0), vt, at_)?;
        let cut = crate::nearest::cut(&seq, t, &own);
        target = Some(time_json(&seq, cut));
        at = Some(cut);
    }
    let (r, info) = app.mutate(a, "Place", |p| {
        if fresh {
            ensure!(first_timeline(p, &srcs)? == seq.id, "the project changed while placing; try again");
        }
        follow_footage(p, seq.id, &srcs)?;
        let had: Vec<Id> = p.seq(seq.id).map(|s| s.tracks().map(|t| t.id).collect()).unwrap_or_default();
        let mut t = at.unwrap_or_default();
        let mut out = vec![];
        let mut seen = false;
        for (s, raw, exact) in &specs {
            let own = super::graphics::made(p, s)?;
            let graphic = s.kind == ClipKind::Comp && !s.generator.is_empty();
            let given = s;
            let s = &*own;
            let r = match range {
                Some((r, four)) => ed::following_links(a.bool("linked").unwrap_or(true), || ed::place_range(p, seq.id, s, mode, at.unwrap_or_else(|| app.playhead(&seq)), r, four, vt, at_))?,
                None => ed::following_links(a.bool("linked").unwrap_or(true), || ed::place(p, seq.id, s, mode, t, vt, at_, exact.or(fill)))?,
            };
            for id in r.video.iter() {
                super::graphics::dress(p, seq.id, *id, given)?;
                let (kind, name, schema) = match s.kind {
                    ClipKind::Title => ("title", &raw["preset"], schemas::title()),
                    ClipKind::Comp if graphic => ("generator", &raw["generator"], p.comp(s.comp).context("comp")?.published_schema()),
                    ClipKind::Generator => match schemas::generator(&s.generator) {
                        Some(sc) => ("generator", &raw["generator"], sc),
                        None => continue,
                    },
                    _ => continue,
                };
                let c = p.clip_mut(seq.id, *id)?;
                // a preset of one's own, then what the call gives
                let own = if given.generator.contains(':') { None } else { super::library::own_of(kind, name.as_str().unwrap_or(""))? };
                for (k, v) in own.iter().flat_map(|o| &o.values) {
                    crate::value::set(&mut c.gen_params, schema, k, v, None, None)?
                }
                if let Some(x) = raw["text"].as_str().filter(|_| s.kind == ClipKind::Title) {
                    c.gen_params.set_text("text", x)
                }
                for (k, v) in raw["params"].as_object().into_iter().flatten() {
                    crate::value::set(&mut c.gen_params, schema, k, v, None, None)?
                }
            }
            t = r.end;
            seen |= !r.video.is_empty();
            out.push(json!({"video": r.video.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "audio": r.audio.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "start": time_json(&seq, r.start), "end": time_json(&seq, r.end)}));
        }
        if a.bool("new_tracks") == Some(false) {
            let s = p.seq(seq.id).context("timeline")?;
            let made: Vec<String> = s.tracks().filter(|t| !had.contains(&t.id)).map(|t| s.track_label(t.id)).collect();
            ensure!(made.is_empty(), "{} would have to be made, and new_tracks is false: name tracks that are there and not locked (track, audio_track) or make them targets", made.join(" and "));
        }
        // a track that was named and gets nothing: it was meant for something
        if pn_model::actor() != "person" {
            ensure!(vt.is_none() || seen || at_.is_some(), "track: what is placed is sound and has no picture; audio_track names the track it goes to. Nothing was done");
        }
        Ok(out)
    })?;
    let first = r.first().cloned().unwrap_or(Value::Null);
    let mut o = with(info, if r.len() == 1 { first } else { json!({"placed": r}) });
    if let Some(t) = target {
        o["target_cut"] = t
    }
    Ok(o.into())
}
/// How many clips the clipboard holds; captions that lie beside their clips are not among them, and it is said.
fn held(payload: &Value, of: usize) -> usize {
    let n = payload["clips"].as_array().map_or(0, Vec::len);
    match of - n.min(of) {
        0 => {}
        1 => crate::value::warn("one caption lies beside the clip that it is linked to and is not copied with it".into()),
        k => crate::value::warn(format!("{k} captions lie beside the clips that they are linked to and are not copied with them")),
    }
    n
}
/// Why clips that were moved lie elsewhere than it was asked for.
pub(super) fn stays(seq: &Sequence, clips: &[Id]) -> &'static str {
    let along = seq.gapless && seq.video.first().is_some_and(|v| v.clips.iter().any(|c| clips.contains(&c.id)));
    if along { "the primary storyline has no gaps: a clip that is moved along it goes between two others" } else { "the timeline starts there" }
}
/// Operations that a range of time may be named for, instead of clips.
const RANGED: &[&str] = &["split", "delete", "ripple_delete", "cut", "copy", "move", "nudge", "duplicate", "enable", "disable", "unlink", "rename", "label", "paste_attributes", "remove_attributes"];
fn edit(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    let op = a.op();
    if op == "split_layers" {
        return super::layers::split(app, a, &seq);
    }
    if matches!(op, "align_frame" | "distribute_frame") {
        return super::align_frame::run(app, a, &seq);
    }
    if op == "connect" {
        let clips = a.need_clips("clips", app, &seq)?;
        let to = a.get("clip").is_some().then(|| a.clip("clip", app, &seq)).transpose()?;
        let (r, info) = app.mutate(a, "Connect", |p| ed::gapless::connect(p, sid, &clips, to))?;
        return Ok(with(info, json!({"connected": r.iter().map(|(c, to)| json!({"clip": cid(*c), "to": cid(*to)})).collect::<Vec<_>>(), "gapless": seq.gapless})).into());
    }
    if seq.gapless && matches!(op, "insert_gap" | "lift") {
        let v1 = seq.video.first().map(|t| t.id);
        let named = a.get("tracks").is_some() || a.get("track").is_some();
        let tracks: Vec<Id> = a.list("tracks").iter().chain(a.get("track")).filter_map(|t| crate::args::track_of(t, &seq).ok()).collect();
        ensure!(
            named && !tracks.iter().any(|t| Some(*t) == v1),
            "'{}' is gapless: its primary storyline ({}) has no gaps, and op={op} would leave one there. {}; or switch the timeline to tracks (timeline op=settings values.mode=tracks)",
            seq.name,
            seq.track_label(v1.unwrap_or(0)),
            if op == "lift" { "extract (or ripple_delete) takes it out and closes the time" } else { "place a clip there (insert)" }
        );
    }
    // a stretch of time on some tracks stands for what lies in it
    let ranged = a.get("from").is_some() && !matches!(op, "lift" | "extract");
    if ranged {
        ensure!(RANGED.contains(&op), "op={op} takes no range (from, to, tracks); these do: {}", RANGED.join(", "));
        ensure!(a.get("clips").is_none(), "clips or a range (from, to, tracks), not both");
        ensure!(op != "split" || a.get("at").is_none(), "at or a range (from, to, tracks), not both");
    } else if !matches!(op, "split" | "lift" | "extract" | "move") {
        for k in ["to", "tracks"] {
            ensure!(a.get(k).is_none(), "{k} is of a range: from, to, tracks")
        }
    }
    // tracks that were named are the ones that are meant
    let linked = a.bool("linked").unwrap_or(!ranged || a.get("tracks").is_none());
    let clips = a.clips("clips", app, &seq)?;
    let need = |clips: &[Id]| {
        ensure!(!clips.is_empty() || !ranged, "nothing lies in this range on {}", if a.get("tracks").is_some() { "these tracks" } else { "tracks that are not locked" });
        ensure!(!clips.is_empty(), "'clips' matched nothing (op={op})");
        Ok(())
    };
    let mode = if a.str("mode") == Some("insert") { PlaceMode::Insert } else { PlaceMode::Overwrite };
    let dt = a.dur("dt", seq.rate)?;
    let dtrack = a.i64("dtrack").unwrap_or(0) as i32;
    let at = a.time("at", app, &seq)?;
    if dtrack > 0 {
        // one new track is what a clip above the top one needs; a number that asks for more is a mistake
        for id in &clips {
            let Some((t, _, _)) = seq.find(*id) else { continue };
            let list = seq.list(t.kind);
            let i = list.iter().position(|x| x.id == t.id).unwrap_or(0) as i32 + dtrack;
            let n = list.len() as i32;
            ensure!(i <= n, "dtrack {dtrack}: clip:{id} is on {}, the top one is {}: at most one new track is made on the way (dtrack up to {}); track(op=add) makes more", seq.track_label(t.id), seq.track_label(list[n as usize - 1].id), dtrack - (i - n));
        }
    }
    // what is taken out is on the clipboard then; what nothing was taken from leaves it as it was
    let rehearsal = a.bool("dry_run") == Some(true);
    let mut cut = None;
    let mut tracks = a.tracks("tracks", &seq)?;
    let stretch = match ranged {
        true => {
            let (f, t) = crate::there::range(app, a, &seq)?;
            Some((f.context("a range needs 'from'")?, t.context("a range needs 'to'")?))
        }
        false => None,
    };
    if let (Some((f, t)), "copy") = (stretch, op) {
        // what is copied is not cut on the timeline
        let mut q = Project::clone(&app.project());
        let v = ed::cut_out(&mut q, sid, f, t, &tracks, linked)?;
        need(&v)?;
        let s = q.seq(sid).cloned().context("no timeline")?;
        let all = if linked { ed::expand_linked(&s, &v) } else { v };
        let pl = ed::copy_clips(&q, sid, &all)?;
        let n = held(&pl, all.len());
        app.set_clipboard(pl);
        return Ok(json!({"copied": n}).into());
    }
    if matches!(op, "copy" | "cut") && !ranged {
        need(&clips)?;
        // picture and sound go together, as in every other edit
        let all = if linked { ed::expand_linked(&seq, &clips) } else { clips.clone() };
        let pl = ed::copy_clips(&app.project(), sid, &all)?;
        let n = held(&pl, all.len());
        if op == "copy" {
            app.set_clipboard(pl);
            return Ok(json!({"copied": n}).into());
        }
        cut = Some(pl)
    }
    let (from, to) = match op {
        "lift" | "extract" => crate::there::range(app, a, &seq)?,
        _ if ranged => (None, None),
        _ => (None, a.time("to", app, &seq)?),
    };
    if matches!(op, "lift" | "extract") && !linked && tracks.is_empty() {
        // the tracks that can be edited, each by itself
        tracks = seq.tracks().filter(|t| !seq.fixed(t)).map(|t| t.id).collect();
    }
    let track = a.track("track", &seq)?;
    let clipboard = app.clipboard();
    let key = merge_key(a, &format!("edit:{op}:{clips:?}"));
    let (r, info) = app.mutate_key(a, &format!("{}{}", op[..1].to_uppercase(), &op[1..].replace('_', " ")), &key, |p| {
        let ids = |v: Vec<Id>| json!({"clips": v.into_iter().map(cid).collect::<Vec<_>>()});
        let clips = match stretch {
            Some((f, t)) => ed::cut_out(p, sid, f, t, &tracks, linked)?,
            None => clips.clone(),
        };
        let seq = if ranged { p.seq(sid).cloned().context("no timeline")? } else { seq.clone() };
        if ranged {
            need(&clips)?
        }
        let need = || need(&clips);
        let out = match op {
            "split" if ranged => Value::Null,
            "split" => {
                let t = at.context("split needs 'at'")?;
                ensure!(t <= seq.duration(), "{} is beyond the end of '{}' ({}): nothing to split", tc(&seq, t), seq.name, tc(&seq, seq.duration()));
                if !clips.is_empty() {
                    let mut v = vec![];
                    for c in &clips {
                        if let Some(x) = p.seq(sid).and_then(|s| s.clip(*c)) {
                            if t > x.start && t < x.end() {
                                v.push(ed::split_clip(p, sid, *c, t, linked)?)
                            }
                        }
                    }
                    let where_ = || clips.iter().take(6).filter_map(|c| seq.clip(*c)).map(|c| format!("clip:{} {} to {}", c.id, tc(&seq, c.start), tc(&seq, c.end()))).collect::<Vec<_>>().join(", ");
                    ensure!(!v.is_empty(), "the time does not fall inside any of the given clips: {} is not inside {}", tc(&seq, t), where_());
                    ids(v)
                } else {
                    let v = ed::split(p, sid, t, &tracks, linked)?;
                    // a person's blade may fall beside everything
                    ensure!(!v.is_empty() || pn_model::actor() == "person", "there is nothing to split at {}: no clip lies there{}", tc(&seq, t), if tracks.is_empty() { "" } else { " on these tracks" });
                    ids(v)
                }
            }
            "delete" | "cut" => {
                need()?;
                if op == "cut" && ranged {
                    let all = if linked { ed::expand_linked(&seq, &clips) } else { clips.clone() };
                    let pl = ed::copy_clips(p, sid, &all)?;
                    held(&pl, all.len());
                    cut = Some(pl)
                }
                ed::remove_clips(p, sid, &clips, false, linked)?;
                Value::Null
            }
            "ripple_delete" => {
                need()?;
                ed::remove_clips(p, sid, &clips, true, linked)?;
                Value::Null
            }
            "lift" | "extract" => {
                let (f, t) = (from.context("needs 'from'")?, to.context("needs 'to'")?);
                ensure!(t > f, "'to' must be after 'from'");
                cut = ed::copy_range(p, sid, f, t, &tracks)?;
                if op == "lift" {
                    ed::lift(p, sid, f, t, &tracks)?
                } else {
                    ed::extract(p, sid, f, t, &tracks)?
                }
                Value::Null
            }
            "move" | "nudge" => {
                need()?;
                let d = match (dt, to) {
                    (Some(d), _) => d,
                    (None, Some(t)) => {
                        let first = clips.iter().filter_map(|c| seq.clip(*c)).map(|c| c.start).min().unwrap_or_default();
                        t - first
                    }
                    _ if dtrack != 0 => Time::ZERO,
                    _ => bail!("move needs dt, to or dtrack"),
                };
                let first = clips.iter().filter_map(|c| seq.clip(*c)).map(|c| c.start).min().unwrap_or_default();
                let moved = ed::move_clips(p, sid, &clips, d, dtrack, mode, false, linked)?;
                let now = clips.iter().filter_map(|c| p.seq(sid)?.clip(*c).map(|c| c.start)).min().unwrap_or(first);
                let (want, got) = (seq.rate.to_frame_round(d), seq.rate.to_frame_round(now - first));
                let mut o = ids(moved);
                if want != got && mode == PlaceMode::Overwrite {
                    o["requested_f"] = json!(want);
                    o["applied_f"] = json!(got);
                    o["clamped"] = json!(true);
                    o["stopped_by"] = json!(stays(&seq, &clips));
                }
                o
            }
            "duplicate" => {
                need()?;
                let d = match dt {
                    Some(d) => d,
                    None => {
                        let s: Vec<_> = clips.iter().filter_map(|c| seq.clip(*c)).collect();
                        s.iter().map(|c| c.end()).max().unwrap_or_default() - s.iter().map(|c| c.start).min().unwrap_or_default()
                    }
                };
                // the sound that goes along would lie on that of the first, which it takes away
                if d.0 == 0 && linked && pn_model::actor() != "person" {
                    let with: Vec<Id> = ed::expand_linked(&seq, &clips).into_iter().filter(|i| !clips.contains(i)).collect();
                    ensure!(with.is_empty(), "a copy at the same time would put its linked {} onto the first's, which would be gone; linked=false copies the clips alone, dt puts all of it elsewhere", few_ids(&with));
                }
                ids(ed::move_clips(p, sid, &clips, d, dtrack, mode, true, linked)?)
            }
            "paste" => {
                ensure!(!clipboard.is_null(), "the clipboard is empty; use op=copy first");
                crate::value::pasted(&clipboard);
                // without a track of its own the copy goes where auto-select lets it
                let load = if a.get("dtrack").is_some() { clipboard.clone() } else { ed::onto_selected_tracks(p, sid, &clipboard)? };
                ids(ed::following_links(linked, || ed::paste_clips(p, sid, &load, at.unwrap_or(app.playhead(&seq)), mode, dtrack))?)
            }
            "paste_attributes" => {
                need()?;
                ensure!(!clipboard.is_null(), "the clipboard is empty; use op=copy first");
                crate::value::pasted(&clipboard);
                let what = super::attributes::chosen(a)?;
                ed::paste_chosen(p, sid, &clipboard, &clips, &what)?;
                if what.fades {
                    for (sound, c) in clips.iter().filter_map(|c| p.seq(sid)?.find(*c)).map(|(t, _, c)| (t.kind == TrackKind::Audio, c)) {
                        let from = clipboard["clips"].as_array().into_iter().flatten().find(|x| (x["track"] == "audio") == sound);
                        let t = |k: &str| from.and_then(|x| x["clip"][k].as_i64()).map(Time).unwrap_or_default();
                        for (what, want, has) in [("fade-in", t("fade_in"), c.fade_in), ("fade-out", t("fade_out"), c.fade_out)] {
                            if has < want {
                                crate::value::warn(format!("the {what} of clip:{} '{}' is {} of {} frames: the clip is too short for more", c.id, c.name, seq.rate.to_frame_round(has), seq.rate.to_frame_round(want)))
                            }
                        }
                    }
                }
                if what.attrs.grade {
                    super::leaves::pasted(p, &clipboard);
                    super::leaves::group_goes_on(p, &clips)
                }
                // which kinds were put, and what the copied clip has beside them
                let put = super::attributes::named(a);
                let of: Vec<Clip> = clipboard["clips"].as_array().into_iter().flatten().filter_map(|i| serde_json::from_value(i["clip"].clone()).ok()).take(2).collect();
                if pn_model::actor() != "person" {
                    for c in &of {
                        let ramp = !c.remap.is_empty() || c.freeze;
                        if (c.speed != 1.0 || c.reverse) && !ramp && !what.attrs.speed {
                            value::warn(format!("clip:{} plays at {}{}, which is not among what was pasted ({}): what=[\"speed\"] pastes it", c.id, c.speed, if c.reverse { ", reversed" } else { "" }, put.join(", ")))
                        }
                        if ramp {
                            value::warn(format!("clip:{} {}, which is no attribute that can be pasted: speed(op={}) on the other clips", c.id, if c.freeze { "is frozen" } else { "has a speed ramp" }, if c.freeze { "freeze" } else { "points" }))
                        }
                        if c.stabilization.is_some() {
                            value::warn(format!("clip:{} is stabilised, which is of its own picture and was not pasted: stabilize(op=analyze) on the other clips", c.id))
                        }
                        super::attributes::beside(c, &what)
                    }
                    let half = |sound: bool| clipboard["clips"].as_array().into_iter().flatten().any(|i| (i["track"] == "audio") == sound);
                    super::attributes::reached_nothing(p, &seq, &clips, &put, (half(false), half(true)))
                }
                json!({"pasted": put, "of": of.iter().map(|c| cid(c.id)).collect::<Vec<_>>()})
            }
            "remove_attributes" => {
                need()?;
                ed::remove_attributes(p, sid, &clips, &super::attributes::chosen(a)?, at.unwrap_or(app.playhead(&seq)))?;
                Value::Null
            }
            "join" => {
                need()?;
                for c in &clips {
                    ed::join_through(p, sid, *c)?
                }
                Value::Null
            }
            "enable" | "disable" => {
                need()?;
                ed::set_enabled_with(p, sid, &clips, op == "enable", linked)?;
                Value::Null
            }
            "link" => {
                need()?;
                ed::link(p, sid, &clips)?;
                Value::Null
            }
            "unlink" => {
                need()?;
                ed::unlink(p, sid, &clips)?;
                Value::Null
            }
            "rename" => {
                need()?;
                let n = a.need("name")?;
                for c in &clips {
                    let c = p.clip_mut(sid, *c)?;
                    ensure!(!n.trim().is_empty() || c.name.is_empty(), "a clip needs a name");
                    c.name = n.into()
                }
                Value::Null
            }
            "set" => {
                need()?;
                let role = pn_model::roles::parse(a.need("role")?)?;
                for c in &clips {
                    p.clip_mut(sid, *c)?.role = role.clone()
                }
                json!({"role": if role.is_empty() { "none" } else { role.as_str() }})
            }
            "label" => {
                need()?;
                // `label` names the undo step everywhere; a colour in it is meant as one here
                let l = match (a.str("value"), a.str("label")) {
                    (Some(v), _) => label_of(v)?,
                    (None, Some(l)) => label_of(l).context("the label color goes into value")?,
                    _ => bail!("op=label needs value: a label color"),
                };
                for c in &clips {
                    p.clip_mut(sid, *c)?.label = l
                }
                Value::Null
            }
            "close_gap" => {
                ed::close_gap(p, sid, track.context("needs track")?, at.context("needs at")?)?;
                Value::Null
            }
            "close_all_gaps" => {
                let ts = match track {
                    Some(t) => vec![t],
                    None => seq.video.first().map(|t| vec![t.id]).unwrap_or_default(),
                };
                let mut n = 0;
                for t in &ts {
                    n += ed::close_all_gaps(p, sid, *t)?
                }
                json!({"gaps_closed": n, "track": ts.first().map(|t| seq.track_label(*t))})
            }
            "insert_gap" => {
                let t = at.context("needs at")?;
                ed::insert_gap(p, sid, t, a.dur("dur", seq.rate)?.context("needs dur")?)?;
                if p.seq(sid).is_some_and(|s| s.tracks().all(|t| seq.track(t.id).is_some_and(|w| w.clips == t.clips))) {
                    value::warn(format!("no time was opened: nothing begins at or behind {} on tracks that follow, and what spans it is not cut (edit op=split first)", tc(&seq, t)))
                }
                Value::Null
            }
            "swap" => {
                need()?;
                // the two pictures, when their sounds are named as well
                let found: Vec<_> = clips.iter().filter_map(|c| seq.find(*c)).collect();
                let any = found.iter().any(|f| f.0.kind == TrackKind::Video);
                let s: Vec<Id> = found.iter().filter(|f| !any || f.0.kind == TrackKind::Video).map(|f| f.2.id).collect();
                ensure!(s.len() == 2, "swap needs two adjacent clips");
                ed::swap_clips(p, sid, s[0], s[1], linked)?;
                ids(s)
            }
            "freeze" => {
                need()?;
                let t = at.unwrap_or(app.playhead(&seq));
                // of several the one that is there
                let there = |c: &&Id| seq.find(**c).is_some_and(|f| f.0.kind == TrackKind::Video && f.2.start <= t && t < f.2.end());
                let one = match &clips.iter().filter(there).copied().collect::<Vec<_>>()[..] {
                    _ if clips.len() == 1 => clips[0],
                    [c] => *c,
                    v => bail!("freeze takes one clip, and {} of these {} show a picture at {}{}", v.len(), clips.len(), tc(&seq, t), v.iter().take(8).map(|c| format!(", clip:{c}")).collect::<String>()),
                };
                json!({"clip": cid(ed::insert_freeze(p, sid, one, t, a.dur("dur", seq.rate)?.unwrap_or(Time::SECOND * 2))?)})
            }
            _ => bail!("unknown op {op}"),
        };
        // what the range was made of, where it is still there
        let there: Vec<Id> = if ranged { clips.iter().copied().filter(|c| p.seq(sid).is_some_and(|s| s.clip(*c).is_some())).collect() } else { vec![] };
        Ok(if !there.is_empty() && out["clips"].is_null() {
            with(json!({"clips": there.into_iter().map(cid).collect::<Vec<_>>()}), out)
        } else {
            out
        })
    })?;
    // a cut that was refused or rehearsed leaves the clipboard alone
    if let Some(pl) = cut.filter(|_| !rehearsal) {
        app.set_clipboard(pl)
    }
    Ok(with(info, r).into())
}
fn trim(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    let op = a.op();
    let linked = a.bool("linked").unwrap_or(true);
    // (a roll without an edge is for the cut at the clip's head)
    let head = a.str("edge") == Some("head") || op == "roll" && a.get("edge").is_none();
    if op == "dynamic" {
        return super::takes::dynamic(app, a);
    }
    if op == "extend" {
        return super::takes::extend(app, a);
    }
    if a.get("edits").is_some() {
        return super::takes::set(app, a);
    }
    if op == "to_playhead" {
        let cl = a.need_clips("clips", app, &seq)?;
        let t = a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq));
        if a.bool("keep_sync") == Some(true) {
            let (kept, i) = app.mutate(a, "Trim to playhead", |p| ed::trim_to_in_sync(p, sid, &cl, t, head, linked))?;
            return Ok(with(i, json!({"kept_in_sync": kept_in_sync(&seq, &kept)})).into());
        }
        let (_, i) = app.mutate(a, "Trim to playhead", |p| ed::trim_to_with(p, sid, &cl, t, head, a.bool("ripple").unwrap_or(false), linked))?;
        return Ok(i.into());
    }
    // one clip, under either name
    let id = a.clip(if a.get("clip").is_none() && a.get("clips").is_some() { "clips" } else { "clip" }, app, &seq)?;
    let c = seq.clip(id).unwrap().clone();
    let to = a.time("to", app, &seq)?;
    let range = if op == "set_source" { Some(source_range(&app.project(), &seq, &c, a)?) } else { None };
    let mut delta = match (a.dur("delta", seq.rate)?, to) {
        _ if range.is_some() => Time::ZERO,
        (Some(d), _) => d,
        (None, Some(t)) => t - if head { c.start } else { c.end() },
        _ => bail!("{op} needs delta or to"),
    };
    let key = merge_key(a, &format!("trim:{op}:{id}"));
    // what went along with a ripple that keeps sync: track, clip, padded (above 0) or trimmed
    let mut kept: Vec<ed::KeptInSync> = vec![];
    let (applied, info) = app.mutate_key(a, &format!("Trim: {op}"), &key, |p| {
        let (t, i, _) = seq.find(id).unwrap();
        Ok(match op {
            "resize" if a.bool("overwrite") == Some(true) => ed::trim_set(p, sid, &[(id, head)], ed::TrimBy::Over, delta, linked)?.by,
            // the primary storyline of a gapless timeline has no gaps: what is trimmed there ripples
            "resize" => ed::trim(p, sid, id, head, delta, seq.gapless && seq.video.first().is_some_and(|v| v.clips.iter().any(|x| x.id == id)), linked)?,
            "ripple" if a.bool("keep_sync") == Some(true) => {
                let (by, told) = ed::trim_in_sync(p, sid, id, head, delta, linked)?;
                kept = told;
                by
            }
            "ripple" => ed::trim(p, sid, id, head, delta, true, linked)?,
            "roll" => {
                let (l, r) = if head {
                    (t.adjacent_prev(i).map(|c| c.id).unwrap_or(0), id)
                } else {
                    (id, t.adjacent_next(i).map(|c| c.id).unwrap_or(0))
                };
                ed::roll(p, sid, l, r, delta, linked)?
            }
            "slip" => ed::slip(p, sid, id, delta, linked)?,
            "slide" => ed::slide(p, sid, id, delta, linked)?,
            _ => {
                let (i, o) = range.unwrap_or_default();
                ed::set_source(p, sid, id, i, o, linked)?
            }
        })
    })?;
    // all of it or nothing
    if range.is_some() {
        delta = applied;
    }
    let (want, got) = (seq.rate.to_frame_round(delta), seq.rate.to_frame_round(applied));
    let mut o = json!({"requested_f": want, "applied_f": got, "clamped": want != got});
    if a.bool("keep_sync") == Some(true) {
        o["kept_in_sync"] = kept_in_sync(&seq, &kept)
    }
    if want != got {
        let longer = (want < 0) == head;
        o["stopped_by"] = json!(if matches!(op, "resize" | "ripple") { stopper(app, &seq, id, head, longer, op == "ripple", a.bool("overwrite") == Some(true), linked) } else { "the media or a neighbour ends there".into() })
    }
    Ok(with(info, o).into())
}
/// What was padded or trimmed on the other tracks, so that they stay in sync.
pub(super) fn kept_in_sync(seq: &Sequence, kept: &[ed::KeptInSync]) -> Value {
    let one = |(t, c, by): &ed::KeptInSync| json!({"track": seq.track_label(*t), "clip": cid(*c), if by.0 > 0 { "padded_f" } else { "trimmed_f" }: seq.rate.to_frame_round(by.abs())});
    kept.iter().map(one).collect()
}
/// The part of its media that a clip is to show: what is not given stays.
fn source_range(p: &Project, seq: &Sequence, c: &Clip, a: &Args) -> Result<(Time, Time)> {
    ensure!(a.get("in").is_some() || a.get("out").is_some(), "set_source needs in or out: times of the media");
    let of = |m: &MediaItem| m.info.video.first().map(|v| v.rate).filter(|r| r.num > 0 && r.den > 0);
    let r = match c.kind {
        ClipKind::Media => p.media.get(&c.media).and_then(|m| of(m)),
        _ => p.sequences.get(&c.sequence).map(|q| q.rate),
    };
    let r = r.unwrap_or(seq.rate);
    let (lo, hi) = c.source_range();
    Ok((a.dur("in", r)?.unwrap_or(lo), a.dur("out", r)?.unwrap_or(hi)))
}
/// What keeps the edge of a clip from going further, from how the clips stand now.
fn stopper(app: &App, seq: &Sequence, id: Id, head: bool, longer: bool, ripple: bool, over: bool, linked: bool) -> String {
    let p = app.project();
    // a dry run leaves the timeline as it was: where the neighbour stands is the same
    let Some(q) = p.seq(seq.id) else { return String::new() };
    if !longer {
        return "a clip keeps at least one frame".into();
    }
    for i in if linked { ed::expand_linked(q, &[id]) } else { vec![id] } {
        let Some((t, k, c)) = q.find(i).filter(|(t, ..)| !t.locked) else { continue };
        let beside = if head { t.clips[..k].last() } else { t.clips.get(k + 1) };
        let near = beside.filter(|n| if head { n.end() == c.start } else { n.start == c.end() });
        // what may be covered or moved is not what stops it
        if let (Some(n), false) = (near, ripple || over) {
            return format!("clip:{} on {} is there (op=ripple moves it, op=roll moves the cut, overwrite=true covers it)", n.id, q.track_label(t.id));
        }
        if head && c.start.0 == 0 && !ripple {
            return "the timeline starts there".into();
        }
    }
    format!("the media of clip:{id}{} ends there", if linked { " or of its linked clip" } else { "" })
}
/// A second track with everything that is on it, beside it.
fn duplicate_track(p: &mut Project, sid: Id, track: Id) -> Result<Id> {
    let seq = p.seq(sid).cloned().context("no timeline")?;
    let old = seq.track(track).context("no such track")?.clone();
    let i = seq.list(old.kind).iter().position(|t| t.id == track).context("no such track")?;
    let new = ed::add_track(p, sid, old.kind, Some(i + 1), &old.name)?;
    let clips: Vec<Id> = old.clips.iter().map(|c| c.id).collect();
    if !clips.is_empty() {
        ed::move_clips(p, sid, &clips, Time::ZERO, 1, PlaceMode::Overwrite, true, false)?;
    }
    let fx: Vec<Effect> = old.afx.iter().map(|e| Effect { id: p.new_id(), ..e.clone() }).collect();
    let mut picture = old.fx.clone();
    for e in &mut picture {
        e.id = p.new_id();
        e.masks.iter_mut().for_each(|m| std::sync::Arc::make_mut(m).id = p.new_id())
    }
    let mut feed = old.feed.clone();
    feed.sends.iter_mut().for_each(|x| x.id = p.new_id());
    let t = p.track_mut(sid, new)?;
    // all of it but who it is, what lies on it (put there above) and its lock
    let (name, clips) = (std::mem::take(&mut t.name), std::mem::take(&mut t.clips));
    *t = Track { id: new, name, clips, locked: false, afx: fx, feed, fx: picture, ..Track::clone(&old) };
    Ok(new)
}
fn track(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    let (r, info) = app.mutate(a, "Tracks", |p| {
        let mut r = match a.op() {
            "add" => {
                let k = match a.str("kind").unwrap_or("video") {
                    "audio" => TrackKind::Audio,
                    "subtitle" => TrackKind::Subtitle,
                    _ => TrackKind::Video,
                };
                let at = a.i64("index").map(|i| crate::reasons::place("index", i, seq.list(k).len())).transpose()?;
                let id = ed::add_track(p, sid, k, at, a.str("name").unwrap_or(""))?;
                json!({"track": p.seq(sid).unwrap().track_label(id), "id": id})
            }
            "duplicate" => {
                let mut of = a.tracks("tracks", &seq)?;
                of.extend(a.track("track", &seq)?);
                ensure!(!of.is_empty(), "track is required");
                let mut made: Vec<(Id, Id)> = vec![];
                for t in of {
                    if !made.iter().any(|m| m.0 == t) {
                        made.push((t, duplicate_track(p, sid, t)?))
                    }
                }
                // what was duplicated together listens to its own
                for (_, n) in &made {
                    let t = p.track_mut(sid, *n)?;
                    for (k, _) in pn_model::duck::LISTENS {
                        if let Some(x) = pn_model::duck::named(&t.audio, k).and_then(|s| made.iter().find(|m| m.0 == s)) {
                            pn_model::duck::set_named(&mut t.audio, k, Some(x.1))
                        }
                    }
                    pn_model::duck::fx_follow(&mut t.afx, &made.iter().copied().collect());
                }
                let q = p.seq(sid).unwrap();
                let say = |id: Id| json!({"track": q.track_label(id), "id": id});
                match made[..] {
                    [(_, id)] => say(id),
                    _ => json!({"tracks": made.iter().map(|m| say(m.1)).collect::<Vec<_>>()}),
                }
            }
            "remove" => {
                ed::remove_track(p, sid, a.track("track", &seq)?.context("track is required")?)?;
                Value::Null
            }
            "move" => {
                ed::move_track(
                    p,
                    sid,
                    a.track("track", &seq)?.context("track is required")?,
                    crate::reasons::index(a, "index", seq.tracks().count().saturating_sub(1))?,
                )?;
                Value::Null
            }
            "target" => {
                let id = a.track("track", &seq)?.context("track is required")?;
                super::patch::set(p, sid, id, a.need("source")?)?;
                json!({"destinations": super::patch::list(p.seq(sid).context("timeline")?)})
            }
            "folder" => super::folders::put(p, &seq, a)?,
            _ if a.str("track") == Some("master") => {
                for (k, v) in a.get("values").and_then(|v| v.as_object()).context("values is required")? {
                    match k.as_str() {
                        "muted" => p.seq_mut(sid)?.master_muted = v.as_bool().context("muted must be true/false")?,
                        "format" => {
                            let f = v.as_str().and_then(pn_model::ChannelFormat::parse).filter(|f| f.of_main());
                            p.seq_mut(sid)?.main_format = f.with_context(|| format!("the main output is mono, stereo, 5.1 or 7.1, not {v}"))?
                        }
                        _ => bail!("the main output has no '{k}'; it has muted and format, and its sound is set with param_set(target=master)"),
                    }
                }
                Value::Null
            }
            _ => {
                let id = a.track("track", &seq)?.context("track is required")?;
                for (k, v) in a.get("values").and_then(|v| v.as_object()).into_iter().flatten().filter(|x| matches!(x.0.as_str(), "format" | "output" | "group" | "automation")) {
                    super::mixer::set_feed(p, sid, id, k, v.as_str().with_context(|| format!("{k} must be a word"))?)?;
                }
                for (k, v) in a.get("values").and_then(|v| v.as_object()).context("values is required")? {
                    let b = || v.as_bool().with_context(|| format!("{k} must be true/false"));
                    if k == "locked" {
                        lock_track(p, sid, id, b()?)?;
                        continue;
                    }
                    let t = p.track_mut(sid, id)?;
                    match k.as_str() {
                        "name" => t.name = v.as_str().context("name")?.into(),
                        "muted" | "hidden" => t.muted = b()?,
                        "solo" => t.solo = b()?,
                        "position_lock" => t.position_lock = b()?,
                        "sync_lock" => t.sync_lock = b()?,
                        "target" => t.target = b()?,
                        "auto_select" => t.auto_select = b()?,
                        "height" => t.height = super::color::between(v.as_f64().context("height")?, limits::TRACK_HEIGHT, "height", "points")?,
                        "label" => t.label = label_of(v.as_str().context("label")?)?,
                        "format" | "output" | "group" | "automation" => {}
                        _ => bail!("unknown track property '{k}'"),
                    }
                }
                Value::Null
            }
        };
        // tracks are called by their place: what is called otherwise now
        let q = p.seq(sid).context("timeline")?;
        let moved = seq.tracks().map(|t| (t, seq.track_label(t.id), q.track_label(t.id))).filter(|(_, was, is)| was != is && !is.is_empty());
        let labels: Vec<Value> = moved.map(|(t, was, is)| json!({"track": format!("track:{}", t.id), "name": t.name, "was": was, "is": is})).collect();
        if !labels.is_empty() {
            r = with(json!({"labels": labels}), r)
        }
        Ok(r)
    })?;
    Ok(with(info, r).into())
}
/// (`track op=set`, `param_set`, variants of a story)
pub(super) use pn_model::edit::{lock_track, unlink_widows};
pub(super) fn speed(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    let clips = if a.get("clips").is_some() { a.need_clips("clips", app, &seq)? } else { vec![a.clip("clip", app, &seq)?] };
    let ripple = a.bool("ripple").unwrap_or(true);
    let linked = a.bool("linked").unwrap_or(true);
    let len = a.dur("dur", seq.rate)?;
    let (_, info) = app.mutate(a, "Speed", |p| {
        for id in &clips {
            match a.op() {
                "set" => {
                    let s = a.f64("speed").unwrap_or_else(|| seq.clip(*id).map(|c| c.speed).unwrap_or(1.0));
                    ensure!(s.is_finite() && s.abs() >= 0.01 && s.abs() <= 100.0, "speed must be within 0.01..100");
                    ed::set_speed(
                        p,
                        sid,
                        *id,
                        s.abs(),
                        a.bool("reverse").unwrap_or(s < 0.0),
                        ripple,
                        a.bool("keep_duration").unwrap_or(false),
                        linked,
                    )?;
                    if let Some(pp) = a.bool("preserve_pitch") {
                        // the pitch is of the sound that goes along
                        let with = if linked { ed::expand_linked(&seq, &[*id]) } else { vec![*id] };
                        let heard: Vec<Id> = with.into_iter().filter(|i| seq.find(*i).is_some_and(|f| f.0.kind == TrackKind::Audio)).collect();
                        ensure!(!heard.is_empty() || pn_model::actor() == "person", "preserve_pitch is of sound, and no sound goes along with clip:{id}; nothing was done");
                        p.clip_mut(sid, *id)?.preserve_pitch = pp;
                        for i in heard {
                            p.clip_mut(sid, i)?.preserve_pitch = pp
                        }
                    }
                }
                "points" => {
                    let pts = a
                        .list("points")
                        .iter()
                        .map(|v| {
                            let most = limits::TIMELINE.secs();
                            let time = json!({"type": "number", "minimum": -most, "maximum": most});
                            let v = crate::check::members("points", json!({"t": time, "src": time, "interp": {"type": "string", "enum": ["linear", "hold", "bezier"]}, "ease": {"type": "array", "items": {"type": "number", "minimum": 0.0, "maximum": 1.0}, "minItems": 4, "maxItems": 4}}), v)?;
                            Ok(RemapPoint {
                                t: Time::from_secs(v["t"].as_f64().context("points need t (seconds)")?),
                                src: Time::from_secs(v["src"].as_f64().context("points need src (seconds)")?),
                                interp: if v["interp"].is_null() { Interp::default() } else { serde_json::from_value(v["interp"].clone()).context("points: interp must be linear|hold|bezier")? },
                                ease: match v["ease"].as_array().map(|e| e.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect::<Vec<_>>()) {
                                    Some(e) => e.try_into().ok().context("points: ease is four numbers from 0 to 1: x1, y1, x2, y2")?,
                                    None => pn_model::EASE_DEFAULT,
                                },
                            })
                        })
                        .collect::<Result<Vec<_>>>()?;
                    set_points(p, sid, *id, pts, ripple, linked, len)?;
                }
                "freeze" => {
                    let t = a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq));
                    ed::set_freeze(p, sid, *id, t)?
                }
                "quality" => {
                    crate::applies::check(p, &seq, &super::params::Target::Clip(*id), "retime")?;
                    let c = p.clip_mut(sid, *id)?;
                    if let Some(m) = a.str("mode") {
                        c.retime = match m {
                            "blend" => RetimeMode::Blend,
                            "optical_flow" => RetimeMode::OpticalFlow,
                            "ml" => RetimeMode::Ml,
                            _ => RetimeMode::Nearest,
                        }
                    }
                    if let Some(r) = a.str("flow_range") {
                        c.flow.range = serde_json::from_value(json!(r))?
                    }
                    if let Some(q) = a.str("flow_quality") {
                        c.flow.quality = serde_json::from_value(json!(q))?
                    }
                }
                _ => {
                    p.clip_mut(sid, *id)?.freeze = false;
                    ed::set_remap(p, sid, *id, vec![], false).ok();
                    ed::set_speed(p, sid, *id, 1.0, false, ripple, false, linked)?
                }
            }
        }
        Ok(())
    })?;
    // (pictures that are repeated unevenly: how, and the even speeds beside it)
    let now = app.project();
    let uneven: Vec<Value> = clips.iter().filter_map(|id| Some(json!({"clip": cid(*id), "cadence": super::everyday::retime::cadence(&now, now.seq(sid)?, *id)?}))).collect();
    if a.op() == "set" && !uneven.is_empty() {
        return Ok(with(info, json!({"uneven": uneven})).into());
    }
    Ok(info.into())
}
/// A speed ramp; linked sound of the same recording takes it too.
pub(super) fn set_points(p: &mut Project, sid: Id, id: Id, pts: Vec<RemapPoint>, ripple: bool, with_sound: bool, len: Option<Time>) -> Result<()> {
    let sounds: Vec<(Id, Time, Id)> = p.seq(sid).map_or(vec![], |s| {
        let picture = s.clip(id).map(|c| (c.media, c.start - c.key_origin, c.link));
        let Some((media, base, link)) = picture.filter(|x| x.2 != 0) else { return vec![] };
        s.audio.iter().flat_map(|t| &t.clips).filter(|c| c.link == link && c.id != id).map(|c| (c.id, c.start - c.key_origin - base, if c.media == media { 0 } else { c.media })).collect()
    });
    let was = p.seq(sid).cloned();
    ed::set_remap_with(p, sid, id, pts.clone(), ripple, len, with_sound)?;
    for (sound, shift, other) in &sounds {
        let (sound, shift, other) = (*sound, *shift, *other);
        // the ramp is written in the time of the clip and its media: it fits sound that shares both
        if !with_sound || other != 0 || shift.0 != 0 {
            crate::value::warn(format!("clip:{sound}, the linked sound, keeps its speed and no longer follows the picture"));
            continue;
        }
        ed::set_remap(p, sid, sound, pts.clone(), false)?;
        let want = p.seq(sid).and_then(|s| Some(s.clip(id)?.end() - s.clip(sound)?.end())).unwrap_or_default();
        if want.0 != 0 {
            ed::trim(p, sid, sound, false, want, false, false)?;
        }
    }
    if let Some(was) = was.filter(|_| pn_model::actor() != "person") {
        let ids = sounds.iter().map(|s| s.0).filter(|_| with_sound);
        std::iter::once(id).chain(ids).filter_map(|i| keys_stay(&was, p.seq(sid)?, i)).for_each(crate::value::warn)
    }
    Ok(())
}
/// Keys are in the time of the clip: a ramp leaves them where they are (a speed takes them along). What that means for those that there are.
fn keys_stay(was: &Sequence, now: &Sequence, id: Id) -> Option<String> {
    let (old, c) = (was.clip(id)?, now.clip(id)?);
    let nodes = c.grade.iter().flat_map(|g| &g.nodes).flat_map(|n| std::iter::once(&n.params).chain(n.windows.iter().map(|w| &w.params)));
    let sets = [&c.video, &c.audio, &c.gen_params].into_iter().chain(c.fx.iter().chain(&c.afx).map(|e| &e.params)).chain(nodes);
    let (mut names, mut all, mut behind): (Vec<String>, usize, usize) = (vec![], 0, 0);
    for v in sets.flat_map(|s| s.iter()) {
        let k = v.keys.as_ref().map_or(&[][..], |k| &k[..]);
        if k.is_empty() {
            continue;
        }
        all += k.len();
        behind += k.iter().filter(|k| k.t > c.key_origin + c.dur && k.t <= old.key_origin + old.dur).count();
        if !names.iter().any(|n| **n == *v.id) {
            names.push(v.id.to_string())
        }
    }
    if all == 0 {
        return None;
    }
    let more = names.len().saturating_sub(4);
    names.truncate(4);
    let of = format!("{}{}", names.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() });
    let end = if behind > 0 { format!(", {behind} of them behind its end ({:.2} s)", c.dur.secs()) } else { String::new() };
    Some(format!("clip:{id}: its {all} key{} ({of}) stay at their times of the clip{end}; another picture lies under them now (keyframe op=move or edit)", if all == 1 { "" } else { "s" }))
}
fn compound(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    if a.op() == "split" {
        return split_nested(app, a, &seq);
    }
    let (r, info) = app.mutate(a, "Compound", |p| {
        Ok(match a.op() {
            "create" => {
                let cl = a.need_clips("clips", app, &seq)?;
                let n = ed::make_compound_with(p, sid, &cl, a.str("name").unwrap_or("Compound"), crate::nested::forced(a))
                    .map_err(|e| if e.to_string().contains("look or sound different") { anyhow!("{e}. force=true makes it all the same; nothing was changed") } else { e })?;
                for w in &n.differs {
                    crate::value::warn(format!("it looks or sounds different: {w}"));
                }
                let inside = p.seq(n.timeline).map_or(0, |q| q.subs.iter().map(|t| t.clips.len()).sum::<usize>());
                if inside > 0 {
                    let (s, is) = if inside == 1 { ("", "is") } else { ("s", "are") };
                    crate::value::warn(format!("{inside} subtitle{s} {is} inside of timeline:{} now: a subtitle file of '{}' does not have them, subtitle(op=export_srt, timeline=timeline:{}) writes them", n.timeline, seq.name, n.timeline));
                }
                // of sound alone: the clip on the audio track
                let mut o = json!({"timeline": format!("timeline:{}", n.timeline), "clip": cid(if n.video != 0 { n.video } else { n.audio })});
                if n.video != 0 && n.audio != 0 {
                    o["sound"] = json!(cid(n.audio))
                }
                if !n.differs.is_empty() {
                    o["differs"] = json!(n.differs)
                }
                o
            }
            "decompose" => {
                ed::decompose(p, sid, a.clip("clip", app, &seq)?)?;
                Value::Null
            }
            "multicam" => {
                let m: Vec<Id> = a.ids("media", "media")?;
                let mut o: Vec<Time> = a.list("offsets").iter().filter_map(Value::as_f64).map(Time::from_secs).collect();
                if a.get("offsets").is_none() {
                    o = vec![Time::ZERO; m.len()]
                }
                ensure!(o.len() == m.len(), "offsets: one for each media, in their order: {} for {} media", o.len(), m.len());
                if a.get("offsets").is_none() && m.len() > 1 && pn_model::actor() != "person" {
                    value::warn("the angles begin together, at the beginning of each media: their timecode and sound were not looked at; offsets (seconds, one for each media) says when each begins".into())
                }
                let angles: Vec<Value> = m.iter().zip(&o).enumerate().map(|(i, (m, o))| json!({"angle": i, "media": mid(*m), "offset_s": o.secs()})).collect();
                json!({"timeline": format!("timeline:{}", ed::make_multicam(p, &m, &o, a.str("name").unwrap_or("Multicam"), seq.rate)?), "angles": angles})
            }
            _ => {
                let id = a.clip("clip", app, &seq)?;
                let cut = a.bool("cut").unwrap_or(true);
                super::multicam::switchable(app, &seq, id)?;
                let at = super::multicam::inside(app, a, &seq, id, cut)?;
                let t = at.unwrap_or(app.playhead(&seq));
                ed::switch_angle(p, sid, id, t, a.u32("angle").context("angle is required")?, cut)?;
                super::multicam::shows(p, &seq, id, if cut { Some(t) } else { None })
            }
        })
    })?;
    Ok(with(info, r).into())
}
fn split_nested(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let name = a.str("name").unwrap_or("");
    let clips: Vec<Id> = match a.get("clips") {
        Some(_) => a.need_clips("clips", app, seq)?.into_iter().filter(|i| seq.clip(*i).is_some_and(|c| c.is_nested())).collect(),
        None => seq.tracks().flat_map(|t| &t.clips).filter(|c| c.is_nested()).map(|c| c.id).collect(),
    };
    ensure!(!clips.is_empty(), "none of these is a compound or multicam clip; nothing was changed");
    let (r, info) = app.mutate(a, "Split compounds", |p| {
        let v = ed::split_nested(p, seq.id, &clips, name)?;
        ensure!(!v.clips.is_empty() || !v.inside.is_empty(), "no other clip shows what these show: it is theirs alone already; nothing was changed");
        let called = |q: &Id| p.seq(*q).map_or(String::new(), |s| s.name.to_string());
        let tl = |q: &Id| format!("timeline:{q}");
        let mut o = json!({"split": v.clips.iter().map(|(old, new, c)| json!({"of": tl(old), "timeline": tl(new), "name": called(new), "clips": c.iter().map(|i| cid(*i)).collect::<Vec<_>>()})).collect::<Vec<_>>()});
        if !v.inside.is_empty() {
            o["inside"] = json!(v.inside.iter().map(|(old, new)| json!({"of": tl(old), "timeline": tl(new), "name": called(new)})).collect::<Vec<_>>())
        }
        Ok(o)
    })?;
    Ok(with(info, r).into())
}

#[cfg(test)]
mod range_tests {
    use super::*;
    #[test]
    fn one_mark_at_a_time() {
        let app = App::new(pn_engine::Engine::new());
        let call = |a: Value| app.call(&Ctx::none(), "timeline", a).map(|o| o.json);
        call(json!({"op": "create", "name": "T", "rate": "25"})).unwrap();
        let marks = || {
            let p = app.project();
            p.active().map(|s| (s.mark_in.map(|t| s.rate.to_frame(t)), s.mark_out.map(|t| s.rate.to_frame(t)))).unwrap()
        };
        call(json!({"op": "set_range", "in": "1"})).unwrap();
        assert_eq!(marks(), (Some(25), None));
        call(json!({"op": "set_range", "out": "3"})).unwrap();
        assert_eq!(marks(), (Some(25), Some(75)));
        call(json!({"op": "set_range", "in": ""})).unwrap();
        assert_eq!(marks(), (None, Some(75)));
        let e = format!("{:#}", call(json!({"op": "set_range", "in": "4"})).unwrap_err());
        assert!(e.contains("out must be after in"), "{e}");
        assert_eq!(marks(), (None, Some(75)));
        call(json!({"op": "clear_range"})).unwrap();
        assert_eq!(marks(), (None, None));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_engine::Engine;
    use std::sync::Arc;
    /// V1: A [0, 48) B [48, 96), both with two seconds of media on both sides; A1: their sound, linked.
    fn app() -> Arc<App> {
        let mut p = Project { next_id: 100, ..Default::default() };
        let r = FrameRate::new(24, 1);
        let f = |n: i64| r.from_frame(n);
        let info = MediaInfo {
            duration: f(480),
            video: vec![VideoStream { rate: r, duration: f(480), width: 1920, height: 1080, frames: 480, ..Default::default() }],
            audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: f(480), ..Default::default() }],
            ..Default::default()
        };
        p.media.insert(7, Arc::new(MediaItem { id: 7, name: "A001".into(), path: "/a.mov".into(), info, ..Default::default() }));
        let clip = |id: Id, link: Id, at: i64| Arc::new(Clip { id, link, media: 7, name: format!("c{id}"), start: f(at), dur: f(48), src_in: f(48), ..Default::default() });
        let v = Track { id: 1, clips: vec![clip(10, 5, 0), clip(12, 6, 48)], ..Default::default() };
        let a = Track { id: 2, kind: TrackKind::Audio, clips: vec![clip(11, 5, 0), clip(13, 6, 48)], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: r, video: vec![Arc::new(v)], audio: vec![Arc::new(a)], ..Default::default() });
        App::new(Engine::with(Document::new(p)))
    }
    fn call(a: &App, tool: &str, v: Value) -> Value {
        a.call(&Ctx::none(), tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
    }
    fn at(a: &App, id: Id) -> (i64, i64) {
        let s = a.project().active().cloned().unwrap();
        let c = s.clip(id).unwrap();
        (s.rate.to_frame_round(c.start), s.rate.to_frame_round(c.end()))
    }
    #[test]
    fn resize_covers_the_neighbour_as_far_as_media_reach() {
        let a = app();
        let trim = |d: &str, over: bool| call(&a, "trim", json!({"op": "resize", "clip": "clip:10", "edge": "tail", "delta": d, "overwrite": over}));
        assert_eq!(trim("10f", false)["applied_f"], 0);
        assert_eq!(trim("10f", true)["applied_f"], 10);
        assert_eq!((at(&a, 10), at(&a, 12), at(&a, 11), at(&a, 13)), ((0, 58), (58, 96), (0, 58), (58, 96)));
        // 480 frames of media, 106 used: the neighbour would be gone before they end
        let r = trim("1000f", true);
        assert_eq!((r["applied_f"].as_i64().unwrap(), r["clamped"].as_bool()), (480 - 48 - 58, Some(true)));
        assert!(a.project().active().unwrap().clip(12).is_none());
        a.engine.doc.undo();
        a.engine.doc.undo();
        assert_eq!((at(&a, 10), at(&a, 12)), ((0, 48), (48, 96)));
    }
    #[test]
    fn key_repeats_are_one_step() {
        let a = app();
        let call = |a: &App, tool: &str, args: Value| a.call(&Ctx { actor: "person", ..Ctx::none() }, tool, args).unwrap().json;
        for _ in 0..5 {
            call(&a, "edit", json!({"op": "nudge", "clips": ["clip:12"], "dt": "1f", "merge": true}));
        }
        assert_eq!((at(&a, 12), a.engine.doc.history().len()), ((53, 101), 2));
        call(&a, "edit", json!({"op": "nudge", "clips": ["clip:12"], "dt": "1f"}));
        assert_eq!(a.engine.doc.history().len(), 3);
        for _ in 0..3 {
            call(&a, "trim", json!({"op": "resize", "clip": "clip:12", "edge": "tail", "delta": "1f", "merge": true}));
        }
        assert_eq!((at(&a, 12), a.engine.doc.history().len()), ((54, 105), 4));
        // only a person's repeated keys join: every command of an agent or a script is a step of its own, and merge is no argument of theirs,
        // wherever it stands
        for actor in ["agent:x", "cli"] {
            let n = a.engine.doc.history().len();
            let nudge = json!({"op": "nudge", "clips": ["clip:12"], "dt": "1f"});
            let mut held = nudge.clone();
            held["merge"] = json!(true);
            for (tool, args) in [("edit", held.clone()), ("command_run", json!({"id": "edit", "args": held})), ("batch", json!({"ops": [{"tool": "edit", "args": held}]}))] {
                let e = format!("{:#}", a.call(&Ctx { actor, ..Ctx::none() }, tool, args).err().unwrap());
                assert!(e.contains("unknown argument 'merge'"), "{actor} {tool}: {e}");
            }
            assert_eq!(a.engine.doc.history().len(), n, "{actor}");
            for _ in 0..3 {
                a.call(&Ctx { actor, ..Ctx::none() }, "edit", nudge.clone()).unwrap();
            }
            assert_eq!(a.engine.doc.history().len(), n + 3, "{actor}");
        }
    }
    #[test]
    fn tracks_are_duplicated_with_contents() {
        let a = app();
        call(&a, "track", json!({"op": "set", "track": "A1", "values": {"name": "Dialogue", "label": "teal"}}));
        let r = call(&a, "track", json!({"op": "duplicate", "track": "A1"}));
        assert_eq!(r["track"], "A2");
        let s = a.project().active().cloned().unwrap();
        assert_eq!((s.audio.len(), s.audio[1].name.as_str(), s.audio[1].label, s.audio[1].clips.len()), (2, "Dialogue", LabelColor::Teal, 2));
        assert!(s.audio[1].clips.iter().all(|c| ![10, 11, 12, 13].contains(&c.id)));
    }
    #[test]
    fn attributes_of_the_copied_clip() {
        let a = app();
        call(&a, "param_set", json!({"target": "clip:10", "values": {"opacity": 50, "zoom": 2}}));
        call(&a, "edit", json!({"op": "copy", "clips": ["clip:10"]}));
        call(&a, "edit", json!({"op": "paste_attributes", "clips": ["clip:12"], "what": ["grade"]}));
        assert!(a.project().active().unwrap().clip(12).unwrap().video.is_default("opacity"));
        call(&a, "edit", json!({"op": "paste_attributes", "clips": ["clip:12"], "what": ["transform"]}));
        let is = |k: &str| a.project().active().unwrap().clip(12).unwrap().video.is_default(k);
        assert!(is("opacity") && !is("zoom"), "opacity is of the composite group");
        call(&a, "edit", json!({"op": "paste_attributes", "clips": ["clip:12"], "what": ["video"]}));
        assert!(!is("opacity") && !is("zoom"));
        assert!(a.call(&Ctx::none(), "edit", json!({"op": "paste_attributes", "clips": ["clip:12"], "what": ["nope"]})).is_err());
    }
}
