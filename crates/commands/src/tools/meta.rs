use super::*;
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "app_info", title: "About and capabilities", zh: "应用信息", core: true, ro: true, destr: false, idem: true, ops: &[],
            desc: "Version, hardware, capabilities and a short how-to. topic: overview (default), version (this one, and a newer one if the person has Pounce look for it), server (version, commit, MCP protocol versions, what this session may do, capabilities), fonts (those of this Mac, liked, allowed in the project, used in it, missing; dictionaries), workflow, time, selectors, performance, media_extensions (who decodes which codec on this Mac: hardware, system, an installed media extension, Pounce; RAW photographs of which cameras), display (the displays of the window: how much brighter than white they can be, now and at most, and whether they are in a reference mode, with the output of the timeline), health (what is wrong with this Mac right now: a full disk, a volume that is gone, no memory, no sound, a GPU that gives up; each with a command that helps).",
            schema: || obj(json!({"topic": en(&["overview", "version", "server", "workflow", "time", "selectors", "performance", "media_extensions", "diagnostics", "display", "fonts", "health"], "Topic.")})), run: info }.into(),
        D { name: "schema_get", title: "Describe commands and parameters", zh: "查询参数表", core: true, ro: true, destr: false, idem: true, ops: &[],
            desc: "Describe anything before using it. kind=tools (all tools, also those not listed), tool (id), coverage (id: an area such as edit, color or audio, or one function: its verbs and what was tested), params (id: clip_video, clip_audio, node, window, title, track_audio), effect(id), transition(id), generator(id), effects/transitions/generators lists, spaces, presets.",
            schema: || req(obj(json!({"kind": en(&["tools", "tool", "params", "effect", "effects", "transition", "transitions", "generator", "generators", "spaces", "presets", "blend_modes", "coverage", "errors"], "What to describe."), "id": st("Item id."), "text": st("Filter.")})), &["kind"]), run: schema }.into(),
        D { name: "command_run", title: "Run any command", zh: "运行命令", core: false, ro: false, destr: true, idem: false, ops: &[],
            desc: "Run any registered tool by id with args, including tools that are not listed to this client (schema_get kind=tools), or a command of the interface by its id (cut.split, panel.nodes; value for those that take one), which needs the app window.",
            schema: || req(obj(json!({"id": st("Tool name, or id of an interface command."), "args": free("Arguments."), "value": st("Value of an interface command.")})), &["id"]), run: command_run }.into(),
        D { name: "batch", title: "Atomic batch", zh: "原子批处理", core: true, ro: false, destr: false, idem: false, ops: &[],
            desc: "Run several operations as one undo step; if any fails nothing is applied. ops: [{\"tool\":\"edit\",\"args\":{...}}, ...]. Results of earlier operations can be referenced with \"$<index>.<path>\" (e.g. \"$0.video.0\" = first video clip created by operation 0); a text that begins with a dollar is written with two (\"$$1.99\"). dry_run returns the diff only. Read tools inside the batch see the draft. rebase=true: others may have edited something else since expect_rev; the batch goes through when they did not touch what it touches, and says what they did (several agents at once: see collab).",
            schema: || req(obj(json!({"ops": objs("[{tool, args}]"), "rebase": boolean("Go through beside edits of others that touch something else."), "force": force_s()})), &["ops"]), run: batch }.into(),
        D { name: "ui_control", title: "Drive the interface", zh: "界面控制", core: true, ro: false, destr: false, idem: false, ops: &["play", "pause", "seek", "step", "state", "page", "select", "command", "menu", "act", "gesture", "script", "set_view", "scopes", "split", "stack"],
            desc: "Transport and interface of the running app. op=play(speed? 0.1 to 64, negative = backwards, with its pitch up to 16; what plays goes on at it | review=true: fast review, longer clips faster) ; pause ; seek(at) ; step(frames) ; state: page, panels, selection, subject, toggles ; page(name: media|cut|edit|compose|color|audio|deliver|photo, or as the page bar says: quick, comp) ; select(clips, objects; the edges of an edit, clip:12.tail and clip:13.head, open the trim editor: trim_editor in state, commands trim.backFive, object.nudgeBackFine, object.nudgeForwardFine, trim.forwardFive, play.loopEdit) ; command(id, value?) runs a command of the interface ; menu(objects?) what the context menu of an object holds (default: of what is selected): verbs, commands with shortcut and why they are unavailable now, the ones used last ; act(path, gesture, value) on an interface element listed by ui_snapshot(kind=tree; through command_run) ; gesture(kind, path, value): the trackpad over an element: scroll, momentum (dx dy), pinch (0.2 = 20 % larger), smart_zoom, swipe (left = back, right = forward), force_click (opens), touch (a finger on the display: tap, double, hold, drag dx dy; two: scroll dx dy, pinch 0.2; three: swipe left; pen dx dy 0.2 1: how hard) ; script(value: one gesture per line) ; a gesture that did nothing is an error that says why, and a script stops there ; set_view(values; multicam.grid: all, 2, 4, 9, 16 or 25 angles at a time, multicam.page: from 1; angles in state) ; scopes(values?: count auto|1|2|4|9, kinds (first place first), intensity, scale, graticule all|main|none, lines, low_pass, full (every pixel), focus, colorize, place docked|window ...) reads or sets the scopes ; split(mode: versions | stills | clips | neighbours | reference: the viewer shows the target beside them; lightbox: a picture of every clip that the filter of Shots keeps; off; value: grid | parts of one picture; without mode: what is shown) ; stack(seqs: the source timeline, then the one that is edited; without: one timeline again) shows two timelines, the upper one to cut from (place source=timeline:5). Without a window only transport and state work.",
            schema: || obj(json!({"speed": num("Playback speed."), "review": boolean("Longer clips faster."), "at": time_s(), "frames": int("Frames to step."), "name": st("Page."), "clips": clips_s(), "objects": strs("Addresses to select: node:12/1, media:3, track:V1."), "id": st("Command id, e.g. cut.split."), "path": st("Element path."), "gesture": st("click, double_click, right_click, hover, drag, drag_to, scroll, set, type, key."), "kind": st("op=gesture: scroll, momentum, pinch, smart_zoom, swipe, force_click, touch."), "value": st("Value of the gesture or command; the script; split: grid or parts."), "values": free("View settings."), "mode": en(SPLIT, "split."), "seqs": strs("stack: the source timeline, then the one that is edited (default: the active one); without it: one timeline again."), "timeline": tl_s()})), run: ui }.into(),
        D { name: "ui_snapshot", title: "See the interface", zh: "界面截图", core: false, ro: true, destr: false, idem: true, ops: &[],
            desc: "Screenshot of the app window (kind=image) or its accessibility tree with element paths (kind=tree). Needs the app window.",
            schema: || obj(json!({"kind": en(&["image", "tree"], "What."), "width": int("Image width."), "panel": st("Only this panel.")})), run: |app, _c, a| { let u = app.ui.read().clone().context("the app window is not open (headless)")?; let (j, bytes, mime) = u.snapshot(a.raw())?; Ok(Out { json: j, images: if bytes.is_empty() { vec![] } else { vec![Image { bytes, mime, label: "ui".into() }] } }) } }.into(),
        D { name: "perf_stats", title: "Performance", zh: "性能统计", core: false, ro: true, destr: false, idem: true, ops: &[],
            desc: "Timing statistics: command, render, decode, GPU, playback (fps, dropped), caches (decoded frames, kept pictures) and memory; av_sync: the output device, the latency it states and the monitoring offset (prefs audio_offset). reset=true clears counters. scope=project: the open project instead: its timelines (how many are read, how many are read when they are first used), clips and media, what opening it took and what its edits take to commit, the memory of the program.",
            schema: || obj(json!({"reset": boolean("Clear after reading."), "scope": en(&["program", "project"], "program (default) or the open project.")})), run: |app, _c, a| { if a.str("scope") == Some("project") { return Ok(project_costs(app).into()) } let c = pn_media::cache::stats(); let o = json!({"timings_ms": perf::all().into_iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>(), "playback": app.engine.playback.stats(), "frame_cache": c, "kept_pictures": app.engine.cache.stats(), "background": {"pace": pace::Class::ALL.iter().map(|k| (k.id(), json!(pace::get(*k)))).collect::<std::collections::BTreeMap<_, _>>(), "tasks": app.engine.background.live()}, "gpu_bytes": pn_gpu::gpu().allocated(), "resident_bytes": sys::resident_memory(), "av_sync": app.engine.sound.sync()}); if a.bool("reset") == Some(true) { perf::reset_all(); app.engine.playback.reset_stats() } Ok(o.into()) } }.into(),
    ]
}
/// What the open project costs (`perf_stats scope=project`): its timelines, how many are read and how many wait until they are first used, its clips
/// and media (at a glance: nothing is read for it), what opening it took, what its edits take to commit, and the memory of the program.
fn project_costs(app: &App) -> Value {
    let p = app.project();
    let (timelines, read_later) = (p.sequences.len(), p.sequences.unread());
    let clips: usize = p.sequences.glances().map(|g| g.clips).sum();
    let took = |k: &'static str| perf::all().into_iter().find(|x| x.0 == k).map(|x| x.1).filter(|s| s.count > 0);
    let ms = |x: f32| (x as f64 * 10.0).round() / 10.0;
    let open = took("project.open").map(|s| json!(ms(s.last)));
    let commit = took("edit.commit").map(|s| json!({"edits": s.count, "median_ms": ms(s.p50), "p95_ms": ms(s.p95), "max_ms": ms(s.max), "last_ms": ms(s.last)}));
    json!({
        "scope": "project", "name": p.name, "timelines": timelines, "read": timelines - read_later, "read_later": read_later, "clips": clips, "media": p.media.len(),
        "open_ms": open, "edit_commit": commit, "resident_bytes": sys::resident_memory(),
        "note": "read_later: timelines that are read when they are first used; open_ms: the last project that was opened here; edit_commit: the edits since this program began (reset=true on perf_stats clears them)",
    })
}
/// What the viewer shows beside the target (`tiles::With`), and the two that are none of those.
const SPLIT: &[&str] = &["off", "versions", "stills", "clips", "neighbours", "reference", "lightbox"];
const BATCH_MOST: usize = 500;
/// Versions of the protocol that the server speaks; a test compares them with the server's.
pub const PROTOCOLS: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25", "2026-07-28"];
fn server(app: &App, c: &Ctx) -> Value {
    let mut may = json!({"allowed": [], "asked": [], "refused": []});
    let mut put = |state: &str, what: &str| may[state].as_array_mut().unwrap().push(json!(what));
    let client = c.actor.strip_prefix("agent:");
    for r in crate::rights::there() {
        // the person and the terminal decide on their own
        put(client.map_or("allowed", |n| crate::rights::state(app, n, r)), r.id());
    }
    // settings that are the person's are asked about every time, and without a window nobody can be asked
    put(match client {
        None => "allowed",
        // "refuse" holds for everything
        Some(n) if app.activity.gated() && crate::rights::ALL.iter().any(|r| crate::rights::state(app, n, *r) != "refused") => "asked",
        Some(_) => "refused",
    }, "settings");
    let choices = |id: &str| schemas::job().def(id).map_or(&[][..], |d| d.choices);
    let mut o = json!({
        "name": "Pounce", "version": env!("CARGO_PKG_VERSION"), "commit": app.commit.get().copied().unwrap_or(""),
        "protocols": PROTOCOLS, "window": app.ui.read().is_some(),
        "rights": may, "may": crate::scopes::of(app, client), "rights_mean": "replace: files that this session did not make (never: recordings, other projects and their media); move: files of the person are moved, renamed or removed; take_over: a project that another process has open; eject: disks; unlock: the lock of a project is taken off; place: new files go into a folder that is neither that of the project nor the temporary one nor among those that the person has given (may.writes_into); record: the microphone (in the window the person answers once for each program, until Pounce quits; agent_rights=allow does not give it); settings: those marked consent in prefs. A session without a window gets rights by its start (pounce mcp --allow ...) or by the setting agent_rights",
        "capabilities": {
            "tools": tools::there().count(), "undo": true, "dry_run": true, "expect_rev": true, "batch": BATCH_MOST, "jobs": true, "pictures": true,
            "interface": app.ui.read().is_some(), "video_codecs": choices("codec"), "audio_codecs": choices("audio"), "image_formats": choices("image_format"),
        }
    });
    // who it is here: a name that Pounce gives (a panel's) is not taken by a program, and it is told so
    if let Some(n) = client {
        o["agent"] = json!(n);
        if let Some(w) = crate::doors::renamed(n) {
            o["renamed"] = json!(w)
        }
    }
    o
}
fn info(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    Ok(match a.str("topic").unwrap_or("overview") {
        "server" => server(app, c),
        "version" => json!({"version": crate::updates::own(), "commit": app.commit.get().copied().unwrap_or(""), "updates": app.updates.json()}),
        "workflow" => json!({"workflow": ["1 media_import(paths) then media_get / color_manage(op=cameras) to see what was detected", "2 choose the transform per camera: color_manage(op=rule_set, match=<space>, mode=managed | lut, lut=<file or builtin>)", "look at a clip before placing it: frame_get(op=media, ids, at=<seconds of the media>); media_get gives its length; place takes in/out of the media or duration, the exact length on the timeline", "3 timeline(op=create) and place(source|sources, mode); ripples never cut what lies on other tracks, ripple_tracks chooses who follows, ripple.stayed names who did not", "4 timeline_get, edit, trim, transition, title, subtitle", "5 frame_get(contact_sheet) and scope_read to judge; grade(op=auto|match), param_set(node:<clip>/1, {...}), grade(op=set_curve), lut(op=look)", "6 audio: param_set(clip/track volume...), fx; music under speech ducks with param_set(track:A2, {duck_on: true, duck_source: \"A1\", duck_amount: 12}); audio_process(op=normalize, target=master) reports what was reached", "7 render(op=presets), then render(op=add, path, preset): without a preset the timeline's size and rate and the mix as it is; delivery in the answer says size, rate, codec and loudness; then job(op=wait)", "Cuts by rule, with reasons (command_run): assemble (montage to music, rough cut from speech, highlights; dry_run first), assemble op=judge and qc measure any cut; media_search finds footage by words; variant makes 9:16, 1:1 or shorter versions that follow; recipe runs whole workflows; privacy covers faces", "Several agents: collab (leases, what others changed), batch(expect_rev, rebase=true), history(op=undo, actor)", "Short of context: timeline_get(format=summary), project_get(format=compact), max_tokens on reading tools, frame_get(op=clip, max_tokens)", "Always verify with frame_get / scope_read; everything is undoable (history)."]}),
        "fonts" => super::spelling::info(app),
        "time" => json!({"accepted": ["4.5 or \"4.5s\" seconds", "\"120f\" frames", "\"00:00:04:12\" timecode", "\"playhead\", \"start\", \"end\", \"in\", \"out\"", "\"marker:name\"", "\"clip:12.start|mid|end\"", "\"+12f\" / \"-1s\" relative to the playhead"], "sources": "in and out of a source are times of the media: \"60f\" counts its own frames", "ticks": "raw values (timeline_get format=full, media_get fields=streams) are ticks: 705600000 per second"}),
        "media_extensions" => json!({"decoders": pn_media::decoders(), "camera_raw": pn_media::adapters::list().iter().map(|(s, by)| json!({"format": s.name, "codec": s.id, "extensions": s.exts, "decoder": by, "instead": s.instead})).collect::<Vec<_>>(), "raw_processors": pn_media::processors(), "raw_photographs": {"NIKON Z f": pn_media::develops("NIKON Z f"), "ILCE-7RM5": pn_media::develops("ILCE-7RM5")}, "notes": "A codec without a decoder: install a media extension that brings one, or Apple's Pro Video Formats, and start Pounce again. A file that Pounce does not read itself is given to the readers of the system, those of media extensions among them. raw_processors: who makes pictures of what a sensor saw, by format (by: extension, system, off, none; pounce: Pounce develops it itself); a movie of ProRes RAW is developed by the RAW processor of macOS where there is one and media_set values {raw_processor: system} chooses it. media_get fields=extensions says which extension reads, decodes and develops a file."}),
        "selectors" => json!({"terms": crate::args::SELECTORS, "combine": "' and ' binds closer than ' or '; 'not ' stands in front of one term; first, last and current choose from what the other terms of their group leave"}),
        "diagnostics" => super::diagnostics::list(app),
        "display" => display(app)?,
        "health" => machine::health(app),
        "performance" => json!({"gpu": pn_gpu::gpu().name(), "recommended_gpu_bytes": pn_gpu::gpu().recommended_memory(), "memory_bytes": sys::physical_memory()}),
        _ => json!({"app": "Pounce", "version": env!("CARGO_PKG_VERSION"), "uptime_s": app.started.elapsed().as_secs(), "gpu": pn_gpu::gpu().name(), "window": app.ui.read().is_some(), "rev": app.engine.doc.revision(), "tools": tools::there().count(), "core_tools": tools::all().iter().filter(|t| t.core).map(|t| t.name).collect::<Vec<_>>(), "topics": ["server", "fonts", "workflow", "time", "selectors", "performance", "media_extensions", "display", "health"], "notes": "Professional editor + grader. Every edit returns a semantic diff and is undoable; use dry_run to preview, batch for atomic multi-step edits, frame_get to look, scope_read to measure."}),
    }.into())
}
/// What the displays can show, and what the timeline is made for.
fn display(app: &App) -> Result<Value> {
    let ui = app.ui.read().clone();
    let shown = match &ui {
        Some(u) => u.control("state", &json!({}))?["displays"].clone(),
        None => json!([]),
    };
    let p = app.project();
    let c = p.active().map_or(std::borrow::Cow::Borrowed(&p.color), |s| p.color_of(s));
    let hdr = pn_color::is_hdr(pn_color::space(&c.output));
    let note = match (ui.is_some(), hdr) {
        (false, _) => "there is no window: no display is looked at",
        (_, true) => "1 is reference white (203 nits of HDR); what is brighter than a display can show is rolled off in the viewer. In a reference mode light is shown as it is meant up to `reference`; else the brightness of the display decides how bright white is",
        _ => "the output is SDR: nothing is brighter than white",
    };
    Ok(json!({"displays": shown, "output": {"space": c.output, "hdr": hdr, "peak_nits": c.peak_nits}, "note": note}))
}
fn schema(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let t = a.str("text").unwrap_or("").to_ascii_lowercase();
    let hit = |s: &str| t.is_empty() || s.to_ascii_lowercase().contains(&t);
    let list = |l: Vec<&'static ParamSchema>| {
        l.iter()
            .filter(|s| hit(s.id) || hit(s.en) || s.zh.contains(&t))
            .map(|s| json!({"id": s.id, "name": s.en, "name_zh": s.zh, "category": s.category}))
            .collect::<Vec<_>>()
    };
    let full = |s: &'static ParamSchema| json!({"id": s.id, "name": s.en, "name_zh": s.zh, "params": s.defs.iter().filter(|d| d.group != pn_model::plugins::SECRET).map(|d| params::describe(s, d)).collect::<Vec<_>>()});
    // with a call that puts it there
    let shown = |kind: &str, domain: &str, s: &'static ParamSchema| {
        let mut o = full(s);
        o["examples"] = json!([crate::examples::of_schema(kind, domain, s)]);
        o
    };
    let _ = app;
    Ok(match a.need("kind")? {
        "tools" => json!({"tools": tools::there().filter(|x| hit(x.name) || hit(x.desc) || hit(x.title) || hit(x.title_zh) || hit(crate::help_zh::tool(x.name))).map(|x| json!({"name": x.name, "title": x.title, "title_zh": x.title_zh, "ops": x.ops, "core": x.core})).collect::<Vec<_>>()}),
        "tool" => { let n = a.need("id")?; let x = tools::there().find(|t| t.name == n).with_context(|| format!("unknown tool '{n}'. Similar: {}. schema_get(kind=tools, text=...) searches names and descriptions.", nearest(n, tools::there().map(|t| t.name)).join(", ")))?; with(json!({"name": x.name, "description": x.desc, "input_schema": x.input_schema(), "listed": x.core || x.name == "command_run", "examples": crate::examples::of(x.name)}), listed::about_arguments(x)) }
        "params" => full(match a.need("id")? { "clip_video" => schemas::clip_video(), "clip_audio" => schemas::clip_audio(), "node" => schemas::node(), "window" => schemas::window(), "title" => schemas::title(), "track_audio" => schemas::track_audio(), "mixer" => schemas::layer(), "transform_node" => schemas::transform_node(), x => bail!("unknown parameter table '{x}'. Tables: clip_video, clip_audio, node, window, title, track_audio, mixer, transform_node; of effects: schema_get(kind=effect, id=...)") }),
        "effects" => json!({"video": list(schemas::all_video_fx().collect()), "audio": list(schemas::AUDIO_FX.iter().collect())}),
        // one id may name a video and an audio effect (noise_reduction): both are shown, each with where it applies
        "effect" => {
            let id = a.need("id")?;
            match (schemas::video_fx(id), schemas::audio_fx(id)) {
                (Some(v), Some(s)) => json!({"id": id, "domains": {"video": shown("effect", "video", v), "audio": shown("effect", "audio", s)}, "note": "Where the effect is added decides which one it is; fx(op=add) takes domain."}),
                (None, Some(s)) => shown("effect", "audio", s),
                _ => shown("effect", "video", params::fx_schema(id)?),
            }
        }
        "transitions" => json!({"transitions": list(schemas::all_transitions().collect()), "default": {"type": "cross_dissolve", "sound": "audio_fade", "dur": "1 s", "align": "center"}, "note": "default: what transition(op=set|add|add_all|toggle) uses where the call says nothing, the same for everybody; a person's preference (op=default) is only read by the interface, which says it in its calls."}),
        "transition" => shown("transition", "", schemas::transition(a.need("id")?).context("unknown transition")?),
        "generators" => json!({"generators": list(schemas::all_generators().collect())}),
        "generator" => shown("generator", "", schemas::generator(a.need("id")?).context("unknown generator")?),
        "errors" => json!({"errors": crate::errors::list(), "note": "A refusal has its words and, as structured content, error: {code, message, en, zh, hint, hint_zh, field, valid, nearest, call}."}),
        "coverage" => coverage(a.str("id").unwrap_or("core"))?,
        "spaces" => json!({"spaces": pn_color::spaces().into_iter().filter(|s| hit(s.id) || hit(s.name)).map(|s| json!({"id": s.id, "name": s.name})).collect::<Vec<_>>()}),
        "presets" => json!({"render": pn_engine::export::PRESETS.iter().map(|p| p.id).collect::<Vec<_>>(), "titles": schemas::TITLE_PRESETS.iter().map(|p| p.id).collect::<Vec<_>>(), "looks": pn_color::looks::LOOKS.iter().map(|l| l.id).collect::<Vec<_>>()}),
        _ => json!({"blend_modes": schemas::BLEND_MODES}),
    }.into())
}
/// The functions of an area (or one of them) with their verbs and what was tested when this was built.
fn coverage(id: &str) -> Result<Value> {
    let items: Vec<Value> = serde_json::from_str(include_str!("../../../../docs/roadmap.json"))?;
    let tested: Vec<Value> = serde_json::from_str(include_str!("../../../../docs/qa/coverage.json"))?;
    // (what this version holds back is none of its items)
    let held = |i: &&Value| i["mcp"].as_array().is_some_and(|l| !l.is_empty() && l.iter().all(|m| m["params"].as_str().and_then(|p| p.split([',', ' ']).find_map(|x| x.trim().strip_prefix("op="))).is_some_and(|op| crate::doors::held_call(m["tool"].as_str().unwrap_or(""), op).is_some())));
    let mine: Vec<&Value> = items.iter().filter(|i| i.as_object().is_some_and(|o| o.values().any(|v| v == id))).filter(|i| !held(i)).collect();
    ensure!(!mine.is_empty(), "'{id}' is neither an area nor a function of Pounce");
    let verbs = |i: &Value| -> Vec<String> {
        let all = i["mcp"].as_array().into_iter().flatten().filter_map(|m| m["tool"].as_str());
        all.filter(|t| find(t).is_some()).map(str::to_string).collect()
    };
    let list: Vec<Value> = mine
        .iter()
        .map(|i| {
            let t = tested.iter().find(|t| t["item"] == i["id"]);
            json!({"id": i["id"], "name": i["en"], "name_zh": i["zh"], "status": i["status"], "verbs": verbs(i), "tested": t.map_or("no test", |t| t["verdict"].as_str().unwrap_or("no test"))})
        })
        .collect();
    let ids = |f: &dyn Fn(&Value) -> bool| list.iter().filter(|x| f(x)).map(|x| x["id"].clone()).collect::<Vec<_>>();
    Ok(json!({
        "without_verb": ids(&|x| x["verbs"].as_array().is_some_and(Vec::is_empty)),
        "without_names": ids(&|x| x["name"].as_str().is_none_or(str::is_empty) || x["name_zh"].as_str().is_none_or(str::is_empty)),
        "verified": list.iter().filter(|x| x["tested"] == "verified").count(),
        "items": list
    }))
}
/// "$0.video.0" -> value from earlier results. A text that begins with a dollar is written with two of them.
pub(super) fn subst(v: &Value, res: &[Value]) -> Result<Value> {
    Ok(match v {
        Value::String(s) if s.starts_with("$$") => json!(s[1..]),
        Value::String(s) if s.starts_with('$') && s[1..].starts_with(|c: char| c.is_ascii_digit()) => {
            let text = || format!("(a text that begins with a dollar is written with two: \"${s}\")");
            let mut it = s[1..].split('.');
            let i: usize = it.next().unwrap_or("").parse().with_context(|| format!("bad reference '{s}' {}", text()))?;
            let mut cur = res.get(i).with_context(|| format!("'{s}' refers to operation {i} which has not run yet {}", text()))?;
            for k in it {
                cur = match k.parse::<usize>() {
                    Ok(n) if cur.is_array() => &cur[n],
                    _ => &cur[k],
                };
                ensure!(!cur.is_null(), "'{s}': no '{k}' in the result of operation {i} {}", text())
            }
            cur.clone()
        }
        // another view of the object: "title:$0.clip"
        Value::String(s) if s.split_once(":$").is_some_and(|(k, n)| !k.is_empty() && k.bytes().all(|b| b.is_ascii_lowercase()) && n.starts_with(|c: char| c.is_ascii_digit())) => {
            let (kind, r) = s.split_once(':').unwrap_or_default();
            let v = subst(&Value::String(r.into()), res)?;
            let id = v.as_str().and_then(|v| v.split_once(':')).with_context(|| format!("'{s}': what it refers to is no object"))?.1;
            json!(format!("{kind}:{id}"))
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| subst(x, res)).collect::<Result<_>>()?),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| Ok((k.clone(), subst(x, res)?))).collect::<Result<_>>()?),
        x => x.clone(),
    })
}
fn batch(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let ops = a.list("ops");
    ensure!(!ops.is_empty() && ops.len() <= BATCH_MOST, "ops must hold 1..{BATCH_MOST} operations");
    // looked at before the first one runs: what stands in the wrong place would be ignored
    for (i, o) in ops.iter().enumerate() {
        let o = o.as_object().with_context(|| format!("ops[{i}] must be {{\"tool\": ..., \"args\": {{...}}}}; nothing was done"))?;
        if let Some(k) = o.keys().find(|k| !["tool", "args"].contains(&k.as_str())) {
            bail!("ops[{i}]: unknown key '{k}': an operation has tool and args. '{k}' goes into args if the tool takes it (dry_run rehearses this operation alone, expect_rev and label are the tool's); dry_run beside ops rehearses the whole batch. Nothing was done")
        }
        ensure!(o.get("tool").is_some_and(Value::is_string), "ops[{i}] needs a 'tool', the name of one; nothing was done");
        ensure!(o.get("args").is_none_or(|a| a.is_object() || a.is_null()), "ops[{i}]: args must be an object; nothing was done");
    }
    let pictures = std::cell::RefCell::new(vec![]);
    let steps = || {
        let mut res: Vec<Value> = vec![];
        pictures.borrow_mut().clear();
        for (i, o) in ops.iter().enumerate() {
            if (c.cancelled)() {
                bail!("cancelled")
            }
            (c.progress)(i as f64 / ops.len() as f64, "batch");
            let tool = o["tool"].as_str().with_context(|| format!("ops[{i}] needs a 'tool'"))?;
            ensure!(tool != "batch", "ops[{i}]: a batch cannot run inside a batch");
            let args = subst(o.get("args").unwrap_or(&json!({})), &res).with_context(|| format!("ops[{i}] ({tool})"))?;
            let out = app.call(c, tool, args).map_err(|e| {
                // the force of the batch is for what is left of compounds at its end
                let of = if format!("{e:#}").contains("force=true") { format!(" (force=true goes into the args of ops[{i}]: the force of the batch is another)") } else { String::new() };
                e.context(format!("ops[{i}] ({tool}) failed; nothing was applied{of}"))
            })?;
            pictures.borrow_mut().extend(out.images);
            res.push(out.json);
        }
        Ok(res)
    };
    let (results, info) = if a.bool("rebase") == Some(true) { crate::together::rebased(app, a, "Batch", steps)? } else { app.batch(a, "Batch", steps)? };
    let images = pictures.into_inner();
    let brief: Vec<Value> = results
        .into_iter()
        .map(|mut r| {
            if let Some(o) = r.as_object_mut() {
                o.remove("diff");
            }
            r
        })
        .collect();
    Ok(Out { json: with(info, json!({"results": brief})), images })
}
fn command_run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let id = a.need("id")?;
    ensure!(id != "command_run" && id != "batch", "cannot nest {id}");
    if id.contains('.') {
        // commands of the interface have dotted ids
        let u = app.ui.read().clone().with_context(|| format!("'{id}' is a command of the interface and needs the app window, which is not open"))?;
        return Ok(u.control("command", a.raw())?.into());
    }
    // what was asked of the wrapper (a revision, a label) is asked of the command; a rehearsal is one to its end (`Args::rehearse`)
    let mut args = a.get("args").cloned().unwrap_or(json!({}));
    if let Some(m) = args.as_object_mut().filter(|_| find(id).is_some_and(|t| !t.read_only)) {
        for k in ["expect_rev", "label"] {
            if let Some(v) = a.get(k) {
                m.entry(k).or_insert_with(|| v.clone());
            }
        }
    }
    app.call(c, id, args)
}
fn ui(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let pb = &app.engine.playback;
    let seq = app.seq(a).ok();
    match a.op() {
        "play" => match (a.bool("review"), a.f64("speed")) {
            (Some(true), _) => pb.play_review(),
            (_, v) => {
                let v = v.unwrap_or(1.0);
                ensure!(v.abs() >= 0.1, "speed is 0.1 to 64, negative = backwards; op=pause stops");
                let st = pb.state();
                // what plays goes on without a gap where the sound can
                if st.playing && a.get("speed").is_some() && st.speed * v > 0.0 && v.abs().max(st.speed.abs()) <= 16.0 { pb.set_speed(v) } else { pb.play(v) }
            }
        },
        "pause" => pb.pause(),
        "seek" => {
            let s = seq.clone().context("no timeline")?;
            let t = a.need_time("at", app, &s)?;
            // a person may go where nothing is yet
            if c.actor != "person" {
                ensure!(t <= s.duration(), "{} is beyond the end of '{}' ({})", tc(&s, t), s.name, tc(&s, s.duration()));
            }
            pb.seek(t, false)
        }
        "step" => pb.step_frames(a.i64("frames").unwrap_or(1)),
        "state" => {
            let st = pb.state();
            let mut o = json!({"playing": st.playing, "speed": st.speed, "review": st.review, "at": seq.map(|s| time_json(&s, st.t)), "stats": pb.stats()});
            let u = app.ui.read().clone();
            if let Some(Value::Object(m)) = u.map(|u| u.control("state", a.raw())).transpose()? {
                for (k, v) in m {
                    o[k] = v
                }
            }
            return Ok(o.into());
        }
        op => {
            // settings reach the window by this way too
            if let Some(v) = a.get("values").and_then(|v| v.as_object()) {
                prefs::need_consent(app, c, v.iter().filter(|(k, _)| k.starts_with("app.")))?
            }
            let u = app.ui.read().clone().with_context(|| format!("'{op}' needs the app window, which is not open"))?;
            let mut v = a.raw().clone();
            if op == "select" {
                if let Some(s) = seq.as_ref().filter(|_| a.get("clips").is_some()) {
                    v["clips"] = json!(a.clips("clips", app, s)?)
                }
            }
            return Ok(u.control(op, &v)?.into());
        }
    }
    let st = pb.state();
    Ok(json!({"playing": st.playing, "speed": st.speed, "review": st.review, "at": seq.map(|s| time_json(&s, st.t)), "stats": pb.stats()}).into())
}
