use super::*;
use pn_color as pc;
use pn_model::edit as ed;
use pn_model::limits;
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "color_manage", title: "Colour management", zh: "色彩管理", core: true, ro: false, destr: false, idem: true, ops: &["get", "set", "spaces", "register", "unregister", "adopt", "keep", "input", "input_lut", "rule_set", "rule_remove", "cameras", "ocio", "trim", "hdr10plus", "hdrvivid", "dolby"],
            desc: "How camera code values reach the screen. op=get ; set(values:{working: davinci-intermediate|acescct, output: rec709|display-p3|pq|hlg|..., peak_nits, paper_white, drt: pounce2 (what new projects have)|pounce (turns the hue of saturated colours)|filmic|aces|aces2 (the output transform of ACES 2.0)|hue (the hue of the light everywhere)|ocio (a view of the OpenColorIO configuration)|none, contrast (of the rendering, 1: that of its look), science: aces (works in ACEScct where it does not work in ACES, renders by ACES 2.0)|pounce, version: 2.0 (of ACES; its output transforms), aces_output: name of an output of ACES 2.0 (spaces lists them: sets output, peak_nits and gamut_limit, renders by ACES 2.0), gamut_compress (the gamut compression of ACES 1.3 on the light of cameras), gamut_limit: none|p3|rec709 (colours stay in it, in an output that holds more), white: own|d60|dci (that of the picture), sdr_to_hdr: direct (white at paper_white, all of it as bright against that) |expand (inverse tone mapping of BT.2446: white at paper_white, dark and mid tones as on a display of SDR), hdr_to_sdr: render (as light, by drt)|bt2408 (its tone mapping: paper_white at white, what is brighter rolled off), default: managed|lut|bypass, monitor_lut: {viewer, feed, scopes, output} (LUTs that only the viewers, the clean feed on other displays, the scopes or the output of a video card see, never a render; \"\" none), broadcast_safe: none|nominal|preferred (EBU R 103: R, G, B and Y' within 0 to 100 %, or -5 to 105 %: what lies outside is brought inside at the output, every render and the viewers, Y' held and the colour taken towards its grey; what is inside stays), broadcast_show (the viewers stripe what it brings inside)}) ; spaces lists color spaces (without_formula: unpublished ones; own: those of the user library, with their definition) ; register(def: {id, name?, primaries: [[x, y] red, green, blue] | id of a space, white: [x, y] | D65 | D60 | D50 | DCI, curve: linear | id of a space | {gamma} | {gamma, offset, slope, cut} (code = (1 + offset) * x^(1/gamma) - offset above cut, slope * x below) | {log: {a, b, c, d, e, f, cut, base=10}} (code = c * log(a * x + b) + d above cut, e * x + f below), or luts: {to_linear, from_linear} 1D LUT files whose curve is found (fit_error in code values), kind?: camera | working | display | linear, clip?: scene light at which cameras clip} | {file}) keeps a space of one's own in the user library, for every project ; unregister(space) takes it out ; a project carries the definitions of the spaces of one's own that it uses, with the mark of what they are made of (my-space@1a2b...), and looks the same where the library has none or another one of the name; which of two counts is chosen: adopt(space) the library's for this project, keep(space) the project's goes into the library, what is there is kept aside ; cameras lists cameras/spaces in the project with the transform each currently uses ; input(ids media | clips, space|auto, range?, exposure?, lut?, alike?) overrides detection: of media, or of these clips alone (exposure: of their media); where what was recognised is uncertain (cameras: unsure, with the spaces that are likely), alike=true sets the recordings of the same camera that are as uncertain too, in one step; a curve without a published formula (spaces: without_formula) goes through the LUT of its maker that is installed, or lut, in the codes of the camera ; input_lut(ids media | clips, lut, lut_input?, lut_output?, lut_mix?) uses a LUT as the camera transform of these media, or of single clips ('' takes it away), and says which space it assumes the LUT expects and why ; rule_set(match: color-space id, model:<camera>, make: lens: iso:<n or a-b> reel: codec: file:<text> or <tag>=<text> of the file, several with ' & ', mode: managed|lut|bypass, lut?, lut_input?, lut_output?, lut_mix?, look?, look_mix?) chooses the transform for every clip of a camera (e.g. match=nlog mode=lut lut=/path/N-Log.cube) ; rule_remove(match) ; ocio(config?, display?, view?, looks?, text?) an OpenColorIO configuration (version 1 or 2; config: its file or folder, an archive .ocioz, or ocio://name of one built in: default, cg-config-latest, studio-config-latest and the versioned names; \"\" takes it away): what it holds (spaces, displays, views, looks; text: spaces that have it) ; with display and view (default the first) that view renders the project, and the output becomes the space it is made for; looks in place of its own ; the effect and node ocio use its spaces, views, looks, files and CDLs (schema_get kind=effect id=ocio) ; trim(target?, values?, clips? | whole?, show?, remove?) deliverables of one timeline: trim(target, values: {output, peak_nits, paper_white, gamut_limit, drt}) makes a target or changes it ; with clips, values are parameters of a node (exposure, gain, saturation, position, zoom and the rest) that these clips have for the target, behind their grades, null resets one ; whole=true: what the timeline has for it, output sizing (blanking) among them ; show=true: the timeline is seen, measured and rendered for the target (show=false: for none) ; remove=true takes the target away, or what clips or the timeline have for it ; without target: the targets, and how many clips each has trimmed ; param_set target trim:<clip>/<target> is the same, render settings {target} renders for one whatever is shown. Dynamic HDR metadata of every picture: hdr10plus (SMPTE ST 2094-40, the format known as HDR10+, exchanged as .json) and hdrvivid (CUVA HDR Vivid, T/UWA 005.1-2022, as .xml) (path: a movie or such a file | media, to?: writes the file of it, overwrite?) reads it and shows it in runs of frames that are alike ; a render carries it in HEVC with the settings dynamic_hdr (source: what the recordings say of the frames that are shown | file) and dynamic_hdr_file ; analyze=true would make it from pictures, which is not there: the holders license that (making says why). dolby(path?: an .xml of Dolby Vision metadata, to?: the .xml they are written to, remove?) keeps the metadata that other tools made with the timeline and hands them on byte for byte; without arguments: what it has.",
            schema: || obj(json!({"values": free("Project color settings."), "def": free("A space."), "ids": strs("media ids"), "clips": clips_s(), "space": st("Color space id or auto."), "range": en(&["auto", "video", "full"], "Data levels."), "alike": boolean("input: recordings of the same camera that are as uncertain too."), "exposure": num("Stops."), "match": st("Color-space id, or model:<text>."), "mode": en(&["managed", "lut", "bypass", "inherit"], "Transform mode."), "lut": st("LUT path or builtin:<id>."), "lut_input": st("Space the LUT expects: auto (default, judged from the LUT name, else the clip's own), native (no conversion) or a color-space id."), "lut_output": st("Space the LUT emits (default rec709)."), "lut_mix": num("0..1"), "look": st("Creative look LUT (path or builtin:<id>)."), "look_mix": num("0..1"), "config": st("ocio: config.ocio, a folder, .ocioz or ocio://name."), "display": st("ocio: display."), "view": st("ocio: view."), "looks": st("ocio: looks in place of the view's own."), "text": st("ocio: spaces that have it."), "target": st("trim: name of the deliverable."), "whole": boolean("trim: of the timeline."), "show": boolean("trim: the timeline is seen for the target."), "remove": boolean("trim, dolby: take it away."), "path": st("hdr10plus, hdrvivid: a movie, or a file of the metadata; dolby: the file."), "media": st("hdr10plus, hdrvivid: media:<id>."), "to": st("hdr10plus, hdrvivid, dolby: the file it is written to (.json, .xml)."), "overwrite": boolean("Replace an existing file."), "analyze": boolean("hdr10plus, hdrvivid, dolby: make it from pictures (not there)."), "timeline": tl_s()})), run: manage }.into(),
        D { name: "lut", title: "LUTs and looks", zh: "LUT 与风格", core: false, ro: false, destr: false, idem: true, ops: &["list", "apply", "look", "clear", "import", "remove", "restore", "info", "export", "convert", "missing", "relink", "preview"],
            desc: "op=list(text?, clip?) built-in looks, camera conversions and LUT files in the library folders, what each expects and whether it fits the clip ; info(lut) ; apply(clips, lut, mix?, node? | stage=camera) puts it in a grade node (default last corrector) or as the camera transform ; look(clips, lut, mix?) creative look after the transform ('' removes) ; clear(clips) ; import(paths) copies LUT files (cube, 3dl, spi3d, spi1d, dat, mga, m3d, vlt, clf, ctf) or folders into the library ; remove(paths) takes files out of the library (kept aside; projects that use them say which), restore(paths?) brings back what was removed ; export(clip, path, size=65 (also 17, 33), space?, shaper?, overwrite?) bakes a clip's full transform+grade into a .cube or .clf: for a display the table nearest to the grade at its worst, for log monitoring the graded log at its points (de2000: how far it is from the grade as it is seen, on colours of the footage, codes: of each channel from the camera's black to the top; worst: the most found, searched around the worst places of its cells, rounded up, at its code, read in tetrahedra as Pounce reads tables, warned over 1; in_cubes: the same read in cubes (trilinear), as many monitors do, often farther off; the file says both in a comment; a table for log monitoring as both are seen through Pounce's own conversion of that log, on seen); for a display more points are never farther off where that can be seen; shaper puts curves in front of the table, which bring log footage nearer and never farther (not every reader takes them: Resolve and Pounce do); it can be cancelled, then there is no file ; what goes in are the clip's camera code values, what comes out is the timeline's output (a display that is fed from the camera), space=log: the codes that the clip is read in (graded log, for a monitor that has its own conversion), or a colour space by name: nothing is rendered for a display where that holds scene light ; convert(lut, path, overwrite?) writes a LUT of any kind that is read as a .cube or .clf: what the table holds, exactly ; missing: LUT files that the project names and that are not there, with uses, nodes and, when the library has one of that name, found ; relink(path, lut?) points a LUT file to another one everywhere in one step, path=folder: the missing ones that lie in it by name ; preview(clip, lut, mix?, node? | stage=camera|look, at?, width?) the picture that applying it would give; nothing is changed.",
            schema: || obj(json!({"text": st("Filter."), "lut": st("Path or builtin:<id>."), "clips": clips_s(), "clip": st("Clip."), "mix": num("0..1"), "node": st("Node id."), "targets": strs("Node addresses (node:12/3) instead of clips."), "stage": en(&["node", "camera", "look"], "Where to apply (look: op=preview; else op=look)."), "lut_input": st("For stage=camera: space the LUT expects."), "paths": strs("Files or folders."), "path": st("Output path; op=relink: the file or folder."), "at": time_s(), "width": int("op=preview: pixels (default 1280)."), "format": en(&["jpeg", "png"], "op=preview."), "overwrite": boolean("Replace an existing file."), "size": int("Cube size."), "shaper": boolean("op=export: curves in front of the table."), "space": st("op=export: display (default: the timeline's output), log (the space the clip is read in), or a colour space."), "timeline": tl_s()})), run: lut }.into(),
        D { name: "grade", title: "Grade", zh: "调色", core: true, ro: false, destr: false, idem: false, ops: &["get", "set_curve", "copy", "apply", "reset", "enable", "disable", "look", "cdl_set", "cdl_export", "cdl_import", "amf_export", "amf_import", "auto", "warp", "pick", "ripple", "pick_white", "pick_grey", "pick_black", "match", "chart", "pipeline", "save", "load", "saved", "saved_remove", "trace", "before_after"],
            desc: "Clip grades. Primary values are set with param_set target node:<clip>/<node>. op=get(clips) nodes with non-default values ; set_curve(clip, node? | targets: node addresses, curve: y|r|g|b|rgb|hue_hue|hue_sat|hue_lum|lum_sat|sat_sat|sat_lum, points:[[x,y],...], [] resets, at? a key of the curves at that time; without it all of their keys are changed) ; apply(from, clips) copies a grade to clips ; copy(clip) then apply without from pastes ; reset(clips, node? | node: address) ; disable(clips) takes the whole grade off, enable brings back the nodes that took off and no others ; look(clips, lut, mix) ; pipeline(clips, mode, lut, lut_input, look...) per-clip transform override (mode=inherit removes) ; before_after(clips?, before?, words?) shows what a grade does: each shot begins as it was, and a line goes over the picture behind which it is graded ; cdl_set(clip, slope, offset, power, sat) ; cdl_export(clips, path, overwrite?) ; cdl_import(path, clips) ; amf_export(clip, path, overwrite?) an ACES Metadata File of what a clip is seen through: the input transform of its colour space, the gamut compression, the grade as a CDL, the output transform (a grade that is more than that, or of a project that works in no space of ACES, is a look in a .clf beside it, and so is the input of a camera that ACES has no transform for) ; amf_import(path, clips, project=true) puts one on clips: colour space, corrections and looks, and of the project (unless project=false) ACES, its space of work, gamut compression and output; what is applied already is left, what is not known here is said ; auto(clips) balances exposure, white balance and (a flat scene) contrast from the image; an exposure that nothing in the picture proves is not set: suggested_exposure of the clip (stops), and suggestion, the call that sets them in one step ; warp(node | targets, points: [[from, from, to, to], ... or [at, at] a pin], plane? hue_sat|chroma_luma, range? 0.25, mode? replace|add) takes colours to others, what is nearer than range goes along smoothly, pins stay, greys stay greys: hue (0 to 1 around) and saturation (1 is more than any colour of Rec.709), or chroma along warp_axis (-1 to 1) and lightness (1 = white); [] takes them away; warp_mix, warp_smooth and warp_axis are parameters of the node ; warp(node, xy, at?) says where the colour of that place lies in both planes ; warp(node) without points tells them, and the mesh ; pick_grey | pick_white | pick_black(clip | node: address, xy: [x, y] of the frame 0..1, at?, keep?) a place that should have no colour: grey turns temperature and tint, white and black set gain and lift so that it stands at diffuse white or black (keep: only without colour, as light as it was; black first, then white) ; pick(clip | node: address, xy: [x, y], or patch: [x, y, x, y] two corners of a swept patch, at?, mode? replace | add | subtract, targets? nodes that get the same key) the eyedropper of the qualifier: the key of the node becomes what is seen there, also holds it, or no longer; answers with the ranges and how much of the picture is in the key ; trace(from_seq, to_seq?, rules?, clips?, choose?, dry_run?) gives the clips of an edit the grades that the same recordings have in another one: found by timecode (the same moment of the same recording), by name (the same recording or the same name, the nearest place of it), by similarity (pictures of the recordings that look alike, for what the other rules are not sure of); keyframes stay on their pictures, groups come along; every clip is told with the rule, what else fits, and whether somebody should look: several grades that fit equally well are left to choose ; ripple(clips | group: of this timeline, mode? exact | offset | percentage | append, from?: clip, or node?: address) does the last change of a grade (of the one of these clips that was changed last, of from, of that node) to the others: the same values, as much more or less, or as many times as much; of what was not changed nothing; nodes by number, then by label; append puts the node (default the last one) behind their grades ; match(clips, reference clip, at?, strength?, method? basic|palette, space? working|shown) matches exposure, white, contrast and saturation to a reference clip, by the statistics of the working space (shown: of the picture as it is shown), in the first corrector; palette: its hues, their saturation and lightness too, as hue curves of a node 'Palette match' ; chart(clip, chart? colorchecker (made since November 2014) | colorchecker_2005 | colorchecker_sg | colorchecker_sg_2005 (without it and without quad, whichever of colorchecker and colorchecker_sg is seen) | custom with patches: [[L, a, b], ...] (D50) row by row and columns, at?, quad? its four corners [x, y] from 0 to 1 of the frame, the first patch first, round as a clock; without it the chart is looked for, white? d65|d60|d50|dci of the picture, display? a display that shows the patches as they are through the project's rendering: for what no light can do a small table of its codes is the look of the clip then, where it has no other; without it their light is right) puts a node 'Color chart' in front that makes the camera's light of the patches theirs (its exposure and its mixer, on linear light), and says how far they are apart before and after (ΔE2000) ; save(clip, name?, album? | memory: 1 to 9) keeps the grade as a look in a file that every project can use (memory: one of nine places, what was in it is kept aside) ; saved lists those files ; load(path | memory, clips) applies one ; saved_remove(path) takes one out of the library (kept aside).",
            schema: || obj(with(with(super::trace::args(), json!({"project": boolean("amf_import: settings of the project too (default true)."), "before": en(&["recorded", "ungraded"], "before_after: what is seen first (default: log as it was recorded, anything else without its grade)."), "words": strs("before_after: two words that stand at the picture, [\"Before\", \"After\"].")})), json!({"clips": clips_s(), "clip": st("Clip."), "from": st("Source clip for apply."), "patch": nums("pick: two corners, x, y, x, y."), "reference": st("Reference clip for match."), "method": en(&["basic", "palette"], "match: the palette too."), "plane": en(&["hue_sat", "chroma_luma"], "warp: of which colours."), "range": num("warp: how far a point reaches."), "space": en(&["working", "shown"], "match: whose statistics (default working)."), "node": st("Node id (default first) or address node:<clip>/<node>."), "targets": strs("Node addresses (node:12/3)."), "curve": en(&["y", "r", "g", "b", "rgb", "hue_hue", "hue_sat", "hue_lum", "lum_sat", "sat_sat", "sat_lum"], "Curve (rgb: red, green and blue alike)."), "group": st("ripple: group."), "points": json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}}, "description": "Control points 0..1. Hue/sat curves: y 0.5 = neutral. pick: places of a sweep."}), "lut": st("LUT."), "mix": num("0..1"), "mode": en(&["managed", "lut", "bypass", "inherit", "replace", "add", "subtract", "exact", "offset", "percentage", "append"], "pipeline: managed, lut, bypass or inherit; pick: replace, add or subtract; ripple: exact, offset, percentage or append."), "lut_input": st("Space the LUT expects: auto, native or an id."), "lut_output": st("Space the LUT emits."), "look": st("Look LUT."), "look_mix": num("0..1"), "slope": nums("rgb"), "offset": nums("rgb"), "power": nums("rgb"), "sat": num("Saturation."), "path": st("File."), "overwrite": boolean("Replace an existing file."), "chart": st("chart: colorchecker, colorchecker_2005, colorchecker_sg, colorchecker_sg_2005 or custom."), "quad": json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}}, "description": "chart: its four corners."}), "patches": json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}}, "description": "chart=custom: L, a, b of the patches, row by row."}), "columns": int("chart=custom: patches in a row."), "white": en(&["d65", "d60", "d50", "dci"], "chart: white of the picture."), "display": st("chart: a display that shows the patches as they are."), "name": st("Name of a saved grade."), "album": st("Album (folder) of a saved grade."), "memory": num("save, load: one of nine places (1 to 9)."), "at": time_s(), "xy": nums("Place in the frame, 0..1 from the top left."), "keep": boolean("pick_white, pick_black: take the colour out of the place and leave its lightness."), "strength": num("auto/match strength 0..1"), "timeline": tl_s()}))), run: grade }.into(),
        D { name: "grade_node", title: "Grade nodes", zh: "调色节点", core: false, ro: false, destr: true, idem: false, ops: &["add", "remove", "connect", "disconnect", "insert", "extract", "swap", "set", "move", "copy", "paste", "duplicate", "copy_to", "swap_channels", "window_add", "window_set", "window_remove", "window_duplicate", "window_convert", "share", "unlink", "lock", "rename", "uses", "presets", "preset_save", "preset_apply", "preset_remove", "matte", "alpha_out", "compound", "decompose", "layer"],
            desc: "Node graph of a clip, of the timeline (clip: timeline:3) or of a group (clip: group:5). node may be an id or an address node:<clip>/<node> (then clip is not needed). A group has two graphs, before and after its clips: a node that is named (node, after, from, to) says which. op=add(clip, after? | before? node id, kind=corrector|parallel|layer|splitter|combiner|fx|transform, connect=serial|parallel|layer|outside|free (outside: behind the node, with what its key leaves out: its key connected and inverted), label?, fx? effect id, pos?) ; remove(clip, node) ; connect(clip, from, to, input?, key?) ; disconnect(clip, to, input?, key?) ; insert(clip, node, from?, to?, input?) moves a node onto a wire: what is read, by whom (0 = the output), at which input; nothing: the last one. The answer has the wire, and what is disconnected ; extract(clip, nodes) takes nodes off their wires and keeps them free in the graph ; swap(clip, nodes: two) they change places ; set(clip, node, values:{label, label_color, enabled, lut, lut_mix, pos, strokes: [] (of a key by volume)}) ; move(clip, positions:{node id: [x, y]}) ; copy(clip, nodes) then paste(clip, after?, still? | path? nodes of a still or a saved grade instead) ; duplicate(clip, nodes, positions?) ; copy_to(from: address or nothing for the copied node, targets: addresses, params?, keyframes?) copies settings of a node onto others ; swap_channels(node | targets, channels=rg|gb|rb) the RGB mixer gives two outputs each other's row (mix_r, mix_g, mix_b), keyframes included ; copy(windows) then paste(node) copies windows ; window_add(clip, node, shape=circle|linear|polygon|bezier|gradient, values:{center,size,rotation,softness,opacity}, points?, invert?, combine=add|subtract|intersect) ; window_set(window, values?, points? (with at: a key of the outline at that time, between keys it goes from one to the other), invert?, combine?, name?, enabled?, index? place in the list) ; window_duplicate(window, node?) ; window_convert(window, at?) makes a curve of a circle, rectangle or polygon: the outline it has at that time (the playhead), its track stays ; window_remove(window). Qualifiers are node parameters (qual_on, qual_hue, ...). Shared nodes are one node in several clips of any timeline: a change in one is a change in all, keyframes keep their distance from the head; place in the graph and on/off are each clip's own. share(node, clips?, name?) makes a node shared and puts it behind the last node of other clips ; share(shared: name, clips) puts one there that is shared already ; lock(node, on?) nobody changes it until on: false ; unlink(node) is its clip's own again and looks as it did ; rename(node, name) ; uses(node? | clip? | shared?) where each stands. Copies of clips, grades and nodes keep the link; stills, saved grades, groups and timelines do not. Presets of parts of a node, for every project: preset_save(node, name, params? as in copy_to, default windows, overwrite?), presets, preset_apply(node | targets, name) puts its part in place of theirs, preset_remove(name); some windows and HDR zones come with Pounce. An external matte is the picture of another medium as a key, frame by frame beside that of the clip and where its picture lies: add(clip, kind=matte, media) makes a node that hands it on (connect key=true: the key of another node) ; matte(node, media, channel? luma|alpha|red|green|blue, offset? frames, invert?) makes it a part of a node's own key, which is the product of qualifier, windows and matte (key_gain, key_offset, key_blur, key_invert of the node work on it; key_combine says how it meets a key) ; without media it is taken away. alpha_out(clip, node? the last one with a key, on=true) makes the key of a node the transparency of the clip: what lies below is seen where it is not; of several nodes what all have. node_space (param_set) says on what a node works: a colour space, so its gamma too, or lab; channel_1, channel_2, channel_3 which of its channels it changes (in lab: lightness, a, b). Lift, gamma, gain, offset, contrast, curves of channels, blur, sharpness and noise reduction work on the numbers of that space; what works in light (exposure, temperature, the HDR wheels) is the same in each, and the rest stays in the working space. Compound nodes: compound(clip, nodes, label?) makes nodes of one graph one node with a graph of its own (they read one picture from outside and give one; keys stay inside), in the place of the one of them that is read; decompose(clip, node) puts its nodes back in its place. Both leave the picture as it is. graph: a compound node or a layer, whose graph add, connect, disconnect, paste and duplicate mean where no node that is named tells it (0: the first graph). Layers: up to 8 graphs of a clip, the first one and layers over it, which work one after the other: each goes on from what is below it (set values.source=true: from the source) and lies over that as at a layer mixer (where its key is, by its blend and opacity: param_set node:<clip>/<layer>). layer(clip, index?) adds one with a corrector, on top or at index (2: right over the first graph); layer(clip, node: a layer, index) moves it; remove(node) takes it away with its graph; set(node, values: {enabled, label, source}).",
            schema: || obj(json!({"clip": st("Clip, timeline:<id> or group:<id>."), "graph": st("A compound node or a layer whose graph is meant (0: the first graph)."), "node": st("Node id or address."), "nodes": strs("Node ids."), "windows": strs("Window ids."), "targets": strs("Node addresses."), "after": st("Insert after this node (default: output)."), "before": st("op=add: in front of this node."), "kind": en(&["corrector", "parallel", "layer", "splitter", "combiner", "fx", "transform", "matte"], "Node type."), "connect": en(&["serial", "parallel", "layer", "outside", "free"], "How to connect (free: reads the node after, nothing reads it yet)."), "label": st("Label."), "fx": st("Effect id for fx nodes, or a preset of one."), "still": st("Paste the nodes of this still."), "path": st("Paste the nodes of this saved grade."), "from": st("Node id."), "to": st("Node id (0 = graph output)."), "input": int("Input index."), "key": boolean("Connect as key input."), "values": free("Values."), "pos": nums("Place in the graph: x, y."), "positions": free("Node id -> [x, y]."), "params": strs("copy_to, preset_save: parameters or groups of them, curves, lut, windows (default all; preset_save: windows)."), "keyframes": en(&["with", "only", "without"], "copy_to: with their keyframes (default), what is animated alone, or values at the head."), "channels": en(&["rg", "gb", "rb"], "swap_channels: the two outputs."), "shape": en(&["circle", "linear", "polygon", "bezier", "gradient"], "Window shape."), "points": json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}}, "description": "Polygon/bezier points 0..1."}), "window": st("Window id."), "at": time_s(), "invert": boolean("Invert window."), "combine": en(&["add", "subtract", "intersect"], "Mask operation."), "name": st("Name of a window, a shared node or a preset."), "enabled": boolean("Window has an effect."), "index": int("Place of the window in its list; of a layer, 2 to 8."), "clips": strs("share: clips it goes to."), "shared": st("Name of a shared node."), "on": boolean("lock: locked (default) or not."), "overwrite": boolean("preset_save: replace the preset of that name."), "media": st("matte: media:7."), "channel": en(pn_model::mattes::CHANNELS, "matte: what of its picture is the key (default luma)."), "offset": int("matte: frames of it that come later."), "timeline": tl_s()})), run: node }.into(),
        D { name: "grade_version", title: "Grade versions", zh: "调色版本", core: false, ro: false, destr: true, idem: false, ops: &["add", "list", "select", "remove", "rename", "move", "share", "unshare", "default"],
            desc: "Alternative grades per clip, or of a group (clip: group:5), in order; one of them is in use. op=add(clips, name?) keeps the grade in use as it is and continues in a copy ; list(clip) ; select(clips, index | step: 1 or -1) puts another one in use ; remove(clip, index) not the last one ; rename(clip, index, name) ; move(clip, index, to). Shared versions belong to the source: every clip of it that uses one has the same grade, a change in one is a change in all, with keyframes at the same frames of the source (while it plays at its speed). Two things stay each clip's own: covers of faces, plates and screens (privacy), which no version, pasted grade or reset takes away; and what one call makes another one in each of several clips of a version (auto, match): they have it as a grade of their own then (parted), and the version is as it was. share(clips, name?) makes the version in use one ; select(clips, shared: name) uses it, select(index) goes back to one of the clip's own ; unshare(clips) keeps the look as their own ; default(clip, shared?) clips that are made of that source from now on begin with it (without shared: with none) ; rename(clip, shared, name) and remove(clip, shared): those that use it keep their look. frame_sheet op=compare(clip, with=versions) shows them all, render settings grade_version renders those of a name.",
            schema: || obj(json!({"clips": clips_s(), "clip": st("Clip."), "name": st("Name."), "index": int("Version index (0 based)."), "to": int("New place."), "step": int("Next (1) or previous (-1) version, going around."), "shared": st("A shared version of the source."), "timeline": tl_s()})), run: version }.into(),
        D { name: "grade_group", title: "Grade groups", zh: "调色分组", core: false, ro: false, destr: true, idem: false, ops: &["add", "remove", "list", "rename", "grade", "split", "collapse"],
            desc: "Clips that share a grade before and after their own, in any timeline: a copy of a timeline shares the groups of the first. op=add(clips, group? | name?) puts clips into a group (a new one without group) ; remove(clips) ; list (clips of the timeline, used_in for all timelines) ; rename(group, name) ; grade(group, side=before|after) makes the shared node graph if there is none and returns its nodes; edit them with addresses node:<group>/<node> ; split(clips?, group?, name?) gives clips (without: all of the timeline that are in a group) a copy of their group, so that a change of it is theirs alone ; collapse(clips | group) makes what the group does a part of the clips' own grades (of every version) and takes them out of it: they look as they did. A change of one clip goes to all of a group with grade op=ripple(group); grade_version(clip: group:5) has the versions of a group.",
            schema: || obj(json!({"clips": clips_s(), "group": st("Group id."), "name": st("Name."), "side": en(&["before", "after"], "Before or after the grades of the clips."), "timeline": tl_s()})), run: group }.into(),
        D { name: "still", title: "Stills gallery", zh: "静帧画廊", core: false, ro: false, destr: true, idem: false, ops: &["grab", "list", "apply", "remove", "set"],
            desc: "op=grab(clip? | at?, name?, album?) stores an image + its grade ; list ; apply(id, clips) ; set(id, name?, album?) ; remove(id).",
            schema: || obj(json!({"clip": st("Clip."), "at": time_s(), "name": st("Name."), "album": st("Album."), "id": st("Still id."), "clips": clips_s(), "timeline": tl_s()})), run: still }.into(),
    ]
}
thread_local! {
    /// The LUTs that the running command chooses: what they hold is stored with what it does.
    static CHOSEN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) };
}
/// The LUTs that were chosen on the way to a change of the project.
pub(crate) fn settle(p: &mut Project) {
    let l = forget();
    if !l.is_empty() {
        pn_engine::luts::choose(p, &l)
    }
    // (a draft and a rehearsal name spaces as what is stored does)
    pn_model::own_spaces::settle(p)
}
pub(crate) fn forget() -> Vec<String> {
    CHOSEN.take()
}
/// A LUT that is to be used.
pub(super) fn lut_id(s: &str) -> Result<String> {
    let id = lut_at(s)?;
    if !id.is_empty() {
        crate::makers::lut_used(std::path::Path::new(&id));
        CHOSEN.with_borrow_mut(|c| c.push(id.clone()))
    }
    Ok(id)
}
/// A LUT that is named.
pub(super) fn lut_at(s: &str) -> Result<String> {
    if s.is_empty() {
        return Ok(String::new());
    }
    if let Some(b) = s.strip_prefix("builtin:") {
        ensure!(
            pc::looks::exists(b),
            "no built-in LUT '{b}'. Looks: {}",
            pc::looks::LOOKS.iter().map(|l| l.id).collect::<Vec<_>>().join(", ")
        );
        return Ok(s.into());
    }
    // (by its name as well)
    let plain = |x: &str| x.to_lowercase().replace('&', "and").chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    if let Some(l) = pc::looks::LOOKS.iter().find(|l| l.id == s).or_else(|| pc::looks::LOOKS.iter().find(|l| !plain(s).is_empty() && [l.id, l.en, l.zh].iter().any(|n| plain(n) == plain(s)))) {
        return Ok(format!("builtin:{}", l.id));
    }
    let p = abs_path(s);
    let p = if p.exists() {
        p
    } else {
        library_dirs(&[])
            .into_iter()
            // the name of a file in them, or in a folder of them
            .filter(|_| std::path::Path::new(s).components().all(|c| matches!(c, std::path::Component::Normal(_))))
            .map(|d| d.join(s))
            .find(|x| x.exists())
            .with_context(|| format!("no LUT at '{s}'. Use lut(op=list). Looks: {}", pc::looks::LOOKS.iter().map(|l| l.id).collect::<Vec<_>>().join(", ")))?
    };
    let id = p.to_string_lossy().into_owned();
    // parsed once and kept, so that previews and repeated commands do not read the file again
    pn_render::luts::LutStore::global().lut(&id)?;
    Ok(id)
}
pub(crate) fn library_dirs(extra: &[String]) -> Vec<std::path::PathBuf> {
    let mut v = vec![support_dir().join("LUTs")];
    let _ = std::fs::create_dir_all(&v[0]);
    v.extend(extra.iter().map(|s| abs_path(s)));
    v
}
pub(super) fn lut_files(app: &App) -> Vec<std::path::PathBuf> {
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>, depth: u32) {
        if depth > 6 || out.len() > 5000 {
            return;
        }
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if p.is_dir() {
                walk(&p, out, depth + 1)
            } else if pc::lut_text::FILES.contains(&file_ext(&p.to_string_lossy()).as_str()) {
                out.push(p)
            }
        }
    }
    let mut out = vec![];
    for d in library_dirs(&app.project().lut_dirs) {
        walk(&d, &mut out, 0)
    }
    out.sort();
    out
}
pub(crate) fn pipeline_from(a: &Args, base: ColorPipeline) -> Result<ColorPipeline> {
    let mut p = base;
    if let Some(m) = a.str("mode") {
        p.mode = serde_json::from_value(json!(m))?
    }
    if let Some(l) = a.str("lut") {
        p.lut = lut_id(l)?;
        if a.str("mode").is_none() && !p.lut.is_empty() {
            p.mode = PipelineMode::Lut
        }
    }
    for (k, f) in [("lut_input", 0), ("lut_output", 1)] {
        if let Some(s) = a.str(k) {
            let id = match s {
                "" | "auto" => String::new(),
                "native" if f == 0 => "native".into(),
                s => crate::reasons::space(s)?.id.to_string(),
            };
            if f == 0 { p.lut_input = id } else { p.lut_output = id }
        }
    }
    if let Some(m) = share(a, "lut_mix")? {
        p.lut_mix = m
    }
    if let Some(l) = a.str("look") {
        p.look = lut_id(l)?
    }
    if let Some(m) = share(a, "look_mix")? {
        p.look_mix = m
    }
    ensure!(p.mode != PipelineMode::Lut || !p.lut.is_empty(), "mode=lut needs a lut");
    Ok(p)
}
/// A LUT as the camera transform, of media or of single clips: media_set(op=transform) and grade(op=pipeline) with mode=lut, and what it assumes.
fn input_lut(app: &App, a: &Args) -> Result<Out> {
    let lut = lut_id(a.str("lut").context("lut is required: a file or builtin:<id> ('' takes it away)")?)?;
    ensure!(a.str("mode").is_none_or(|m| m == "lut"), "input_lut is mode=lut; grade(op=pipeline) and media_set(op=transform) take the others");
    let media: Vec<Id> = a.ids("ids", "media")?;
    let seq = app.seq(a);
    let clips = if a.get("clips").is_some() { a.clips("clips", app, seq.as_ref().map_err(|e| anyhow!("{e:#}"))?)? } else { vec![] };
    ensure!(!media.is_empty() || !clips.is_empty(), "give ids (media) or clips");
    let set = |base: &ColorPipeline| -> Result<ColorPipeline> {
        // what was declared for another LUT says nothing about this one
        let fresh = ColorPipeline { look: base.look.clone(), look_mix: base.look_mix, hdr: base.hdr, ..Default::default() };
        if lut.is_empty() {
            return Ok(fresh);
        }
        Ok(ColorPipeline { mode: PipelineMode::Lut, ..pipeline_from(a, if base.lut == lut { base.clone() } else { fresh })? })
    };
    let said = |pl: &ColorPipeline, m: &MediaItem| -> Value {
        let own = m.color_space().to_string();
        if pl.mode != PipelineMode::Lut {
            return json!({"space": own, "transform": pl.mode});
        }
        let (fed, by_name) = pn_render::lut_input_space(pl, pc::space(&own));
        let fed = pc::space_def(fed).map(|d| d.id);
        let why = match (pl.lut_input.as_str(), by_name) {
            ("", true) => "the name of the LUT",
            ("", false) => "nothing says more: the clip's own space",
            ("native", _) => "lut_input=native: the clip's own code values",
            _ => "lut_input",
        };
        let out = if pl.lut_output.is_empty() { "rec709" } else { &pl.lut_output };
        json!({"lut": pl.lut, "space": own, "assumes": fed, "because": why, "converted": fed != Some(own.as_str()), "emits": out, "mix": pl.lut_mix})
    };
    let (list, info) = app.mutate(a, "Input LUT", |p| {
        let mut out = vec![];
        for id in &media {
            let m = p.media_mut(*id)?;
            ensure!(m.info.has_video(), "media:{id} has no picture");
            m.pipeline = set(&m.pipeline)?;
            let m = p.media.get(id).context("no media")?;
            let mut o = said(&p.resolve_pipeline(None, Some(m)), m);
            o["media"] = json!(mid(*id));
            out.push(o)
        }
        for id in &clips {
            let sid = seq.as_ref().map_err(|e| anyhow!("{e:#}"))?.id;
            let of = p.seq(sid).and_then(|s| s.clip(*id)).map_or(0, |c| c.media);
            ensure!(p.media.contains_key(&of), "{} shows no media: a LUT as input converts the picture of a camera", cid(*id));
            ensure!(p.seq(sid).and_then(|s| s.find(*id)).is_some_and(|f| f.0.kind != TrackKind::Audio), "{} is sound: a LUT as input converts a picture", cid(*id));
            ed::mutate_grade(p, sid, *id, |g| {
                g.pipeline = set(&g.pipeline)?;
                Ok(())
            })?;
            let m = p.media.get(&of).context("no media")?;
            let g = p.seq(sid).and_then(|s| s.clip(*id)).and_then(|c| c.grade.clone());
            let mut o = said(&p.resolve_pipeline(g.as_deref(), Some(m)), m);
            o["clip"] = json!(cid(*id));
            out.push(o)
        }
        Ok(out)
    })?;
    Ok(with(info, json!({"luts": list})).into())
}
fn own_names() -> String {
    let v: Vec<String> = pn_engine::spaces::library().spaces.iter().map(|o| o.id.clone()).collect();
    if v.is_empty() { ": there is none".into() } else { format!(": {}", v.join(", ")) }
}
/// What is said of a space of one's own in the list: its name without the mark, its definition, whether the project carries it, what the library has.
fn own_space(p: &Project, x: &pc::own::Own, o: &mut Value) {
    use pn_model::own_spaces::{Beside, OwnSpace};
    let id = x.marked();
    let def = pn_engine::spaces::json_of(x);
    o["called"] = json!(x.id);
    o["in_project"] = json!(p.spaces.iter().any(|s| s.id == id));
    o["in_library"] = json!(match pn_engine::spaces::beside(&OwnSpace { id, def: def.clone() }) {
        Beside::Same => "this one",
        Beside::Nothing => "none of this name",
        Beside::Other => "another one of this name",
        Beside::Bad(_) => "unreadable",
    });
    o["own"] = def
}
/// Which of two spaces of one name counts: the project takes the library's (`adopt`), or the library gets the project's (`keep`).
fn choose_space(app: &App, a: &Args) -> Result<Out> {
    let name = pc::own::plain(a.need("space")?.trim()).to_ascii_lowercase();
    let p = app.project();
    let mine = p.spaces.iter().find(|s| pc::own::plain(&s.id) == name).cloned().with_context(|| format!("the project has no colour space '{name}' of its own. It has: {}", if p.spaces.is_empty() { "none".into() } else { p.spaces.iter().map(|s| pc::own::plain(&s.id)).collect::<Vec<_>>().join(", ") }))?;
    if a.op() == "keep" {
        let own = pc::own::own_space(&mine.id).with_context(|| format!("the colour space '{name}' of the project cannot be read"))?.clone();
        pn_engine::spaces::register(&own, true)?;
        return Ok(json!({"space": name, "library": mine.id, "file": pn_engine::spaces::file_of(&name).to_string_lossy()}).into());
    }
    let lib = pn_engine::spaces::library().spaces.iter().find(|o| o.id == name).map(pc::own::Own::marked).with_context(|| format!("the library has no colour space '{name}'{}", own_names()))?;
    ensure!(lib != mine.id, "the library has the one that the project has: there is nothing to choose");
    let ((), info) = app.mutate(a, "Colour space of the library", |p| {
        pn_model::own_spaces::rename(p, &[(mine.id.clone(), lib.clone())].into());
        Ok(())
    })?;
    Ok(with(info, json!({"space": name, "project": lib})).into())
}
/// A colour space into the user library.
fn register_space(a: &Args) -> Result<Out> {
    let mut def = a.get("def").cloned().context("def is required: {id, primaries, white, curve | luts} or {file}")?;
    let (own, said) = match def.get("file").map(|f| f.as_str().map(abs_path).context("file is a path")).transpose()? {
        Some(f) => {
            ensure!(def.as_object().is_some_and(|m| m.len() == 1), "a file says everything: def is {{file}} alone");
            pn_engine::spaces::read(&f)?
        }
        None => {
            for k in ["to_linear", "from_linear"] {
                if let Some(p) = def["luts"][k].as_str().map(abs_path) {
                    def["luts"][k] = json!(p.to_string_lossy())
                }
            }
            pn_engine::spaces::parse(&def, None)?
        }
    };
    pn_engine::spaces::register(&own, false)?;
    // (whoever registers it has made it: what is made with it is theirs too, `makers`)
    crate::makers::file_kept("Color Spaces", &pn_engine::spaces::file_of(&own.id), &[]);
    let marked = own.marked();
    let mut o = with(json!({"space": own.id, "marked": marked, "name": own.name, "definition": pn_engine::spaces::json_of(&own), "file": pn_engine::spaces::file_of(&own.id).to_string_lossy()}), said);
    // what it is nearest to among those that Pounce has
    if let Some(d) = pc::SPACES.iter().find(|d| pc::find_space(&marked).is_some_and(|s| alike(s.space, d.space))) {
        o["same_as"] = json!(d.id)
    }
    Ok(o.into())
}
/// What a rule is for, in the words it is kept in: every part is known, and a space is written as its id.
fn rule_match(k: &str) -> Result<String> {
    use pn_model::camera_rules::{AND, Asks, FIELDS};
    let part = |x: &str| -> Result<String> {
        Ok(match Asks::of(x) {
            Asks::Field(f, v) => {
                ensure!(!crate::args::blank(v), "'match': {f}: needs a text ({f}:<{}>): an empty one names none", if f == "model" { "camera" } else { "text" });
                if f == "iso" {
                    let n = |s: &str| s.trim().parse::<f64>().is_ok_and(f64::is_finite);
                    ensure!(n(v) || v.split_once('-').is_some_and(|(a, b)| n(a) && n(b)), "'match': iso: is a number or a range (iso:800, iso:800-3200), not '{v}'");
                }
                format!("{f}:{v}")
            }
            Asks::Tag(t, v) => {
                ensure!(!crate::args::blank(t) && !crate::args::blank(v), "'match': <tag>=<text> needs both; media_get(fields=[meta]) lists the tags of a file");
                format!("{t}={v}")
            }
            Asks::Space(s) => crate::reasons::input_space(s).with_context(|| format!("match is a color space id, {} (text) or <tag>=<text>; several with '{AND}'", FIELDS.map(|f| format!("{f}:")).join(" ")))?.id.into(),
        })
    };
    Ok(k.split(AND).map(part).collect::<Result<Vec<_>>>()?.join(AND))
}
/// ACES as a whole, or Pounce's own.
pub(super) fn science(c: &mut ColorSettings, science: Option<&Value>, version: Option<&Value>) -> Result<()> {
    let of = ColorSettings::for_new();
    match science.map(|v| v.as_str().unwrap_or("")) {
        Some("aces") => {
            if !matches!(c.working.as_str(), "acescct" | "acescc" | "acescg") {
                c.working = "acescct".into()
            }
            c.drt = "aces2".into()
        }
        Some("pounce") => {
            ensure!(version.is_none(), "version is of science aces");
            if matches!(c.working.as_str(), "acescct" | "acescc" | "acescg") {
                c.working = of.working
            }
            c.drt = of.drt
        }
        Some(_) => bail!("science must be aces|pounce, not {}", science.unwrap_or(&Value::Null)),
        None => ensure!(c.drt == "aces2", "version is of science aces: say science: aces with it"),
    }
    match version.map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).as_deref() {
        None | Some("2" | "2.0") => Ok(()),
        Some("1.3") => bail!("version: 2.0. The output transforms of ACES 1.3 are not here; its gamut compression is (gamut_compress)"),
        Some(v) => bail!("version: 2.0, not {v}"),
    }
}
pub(super) fn set_aces_output(c: &mut ColorSettings, o: &pc::aces_outputs::Output) {
    (c.drt, c.gamut_limit) = ("aces2".into(), o.limit.into());
    set_output(c, o.space.into(), true);
    c.peak_nits = o.peak
}
/// What a project has of ACES.
fn aces_state(c: &ColorSettings) -> Value {
    if c.drt != "aces2" {
        return Value::Null;
    }
    json!({"version": "2.0", "working": c.working, "output": aces_output(c).map(|o| o.id)})
}
/// The output of ACES 2.0 that a project renders by.
pub(super) fn aces_output(c: &ColorSettings) -> Option<&'static pc::aces_outputs::Output> {
    let space = pc::find_space(&c.output).map_or(c.output.as_str(), |s| s.id);
    pc::aces_outputs::output_of(space, c.peak_nits, &c.gamut_limit).filter(|_| c.drt == "aces2" && c.white.is_empty())
}
/// Two spaces that mean the same colours.
fn alike(a: pc::ColorSpace, b: pc::ColorSpace) -> bool {
    (1..8).all(|i| {
        let v = [0.1 * i as f64, 0.9 - 0.1 * i as f64, 0.5];
        a.convert(b, v).iter().zip(v).all(|(x, y)| (x - y).abs() < 5e-4)
    })
}
fn manage(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "hdr10plus" => return super::dynamic_hdr::run(app, c, a, pn_model::dynamic_hdr::Kind::St2094_40),
        "hdrvivid" => return super::dynamic_hdr::run(app, c, a, pn_model::dynamic_hdr::Kind::Vivid),
        "dolby" => return super::dolby::run(app, a),
        _ => {}
    }
    if a.op() == "input_lut" {
        return input_lut(app, a);
    }
    if a.op() == "ocio" {
        return super::ocio::run(app, a);
    }
    if a.op() == "trim" {
        return super::trims::run(app, a);
    }
    let p = app.project();
    match a.op() {
        "get" => return Ok(json!({"settings": p.color, "rules": p.camera_rules, "aces": aces_state(&p.color)}).into()),
        "register" => return register_space(a),
        "adopt" | "keep" => return choose_space(app, a),
        "unregister" => {
            let id = pc::own::plain(a.need("space")?.trim()).to_ascii_lowercase();
            ensure!(pn_engine::spaces::library().spaces.iter().any(|o| o.id == id), "'{id}' is no colour space of the library{}", own_names());
            pn_engine::spaces::remove(&id)?;
            let carried = pn_model::own_spaces::called(&p, &id);
            return Ok(json!({"removed": id, "carried_by_project": carried}).into());
        }
        "spaces" => return Ok(json!({"spaces": pc::spaces().iter().map(|s| { let mut o = json!({"id": s.id, "name": s.name, "name_zh": s.zh(), "kind": s.cat, "vendor": s.vendor, "scene_referred": s.space.scene_referred()}); if let Some(x) = pc::own::own_space(s.id).filter(|_| pc::delivered(s.id).is_none()) { own_space(&p, x, &mut o) } o }).collect::<Vec<_>>(), "aces_outputs": pc::aces_outputs::OUTPUTS.iter().map(|o| json!({"id": o.id, "name": o.name(), "output": o.space, "peak_nits": o.peak, "gamut_limit": if o.limit.is_empty() { "none" } else { o.limit }})).collect::<Vec<_>>(), "without_formula": pc::UNPUBLISHED.iter().map(|u| json!({"id": u.id, "name": u.name, "vendor": u.vendor, "why": u.why, "lut": pn_engine::looks::closed_lut(&app.engine.looks.library_now(&p), u.id, "").map(|f| &f.path)})).collect::<Vec<_>>()}).into()),
        "cameras" => {
            let mut m: std::collections::BTreeMap<(String, String), Vec<&MediaItem>> = Default::default();
            for x in p.media.values().filter(|m| m.info.has_video()) { m.entry((x.info.camera().to_string(), x.color_space().to_string())).or_default().push(x) }
            return Ok(json!({"cameras": m.iter().map(|((cam, sp), v)| { let pl = p.resolve_pipeline(None, Some(v[0])); json!({"camera": cam, "space": sp, "space_name": pc::input_space(sp).map(|s| s.name), "curve": closed::said(v[0], &pl), "clips": v.len(), "evidence": v[0].info.color_reason, "confidence": v[0].info.color_confidence, "unsure": doubtful(v), "transform": pl, "lut_fed_with": if pl.mode == PipelineMode::Lut && pc::closed(sp).is_some() && matches!(pl.lut_input.as_str(), "native" | "") { json!({"space": sp, "from_lut_name": false, "converted": false}) } else if pl.mode == PipelineMode::Lut { let (sp2, guessed) = pn_render::lut_input_space(&pl, pc::space(sp)); json!({"space": pc::space_def(sp2).map(|d| d.id), "from_lut_name": guessed, "converted": sp2 != pc::space(sp)}) } else { Value::Null }}) }).collect::<Vec<_>>()}).into());
        }
        _ => {}
    }
    let named: Option<(Id, Vec<Id>)> = if a.op() == "input" && a.get("clips").is_some() {
        let s = app.seq(a)?;
        Some((s.id, a.clips("clips", app, &s)?))
    } else {
        None
    };
    let mut rule = Value::Null;
    let mut curves = vec![];
    let its_lut = if a.op() == "input" { a.str("lut").map(lut_id).transpose()? } else { None };
    // what was chosen for one recording goes on to those that are in the same doubt, in one step
    let also = a.bool("alike") == Some(true);
    ensure!(!also || a.op() == "input" && named.is_none() && a.str("space").is_some(), "alike goes with op=input, ids and space: recordings of the same camera that are as uncertain");
    let (mut joined, mut offered) = (vec![], vec![]);
    let key = if a.op() == "input" && named.is_none() && a.str("space").is_some() { format!("{}input {:?} {}", SAME_CHOICE, a.ids("ids", "media")?, a.str("space").unwrap_or("")) } else { String::new() };
    let ((), info) = app.mutate_key(a, "Colour management", &key, |p| {
        match a.op() {
            "set" => {
                let values = a.get("values").and_then(|v| v.as_object()).context("values is required")?;
                // what sets several of the others goes first
                if values.contains_key("science") || values.contains_key("version") {
                    science(&mut p.color, values.get("science"), values.get("version"))?
                }
                if let Some(v) = values.get("aces_output") {
                    let id = v.as_str().with_context(|| format!("aces_output: a name, not {v}"))?;
                    let o = pc::aces_outputs::output(id).with_context(|| format!("aces_output: '{id}' is none of {}", pc::aces_outputs::OUTPUTS.iter().map(|o| o.id).collect::<Vec<_>>().join(", ")))?;
                    set_aces_output(&mut p.color, o)
                }
                for (k, v) in values {
                    let sp = || -> Result<String> {
                        Ok(crate::reasons::space(v.as_str().context("string")?)?.id.into())
                    };
                    match k.as_str() {
                        "working" => p.color.working = sp()?,
                        "output" => {
                            let id = sp()?;
                            set_output(&mut p.color, id, values.contains_key("peak_nits"))
                        }
                        "peak_nits" => p.color.peak_nits = nits(v, k, limits::PEAK)?,
                        "paper_white" => p.color.paper_white = nits(v, k, limits::WHITE)?,
                        "drt" => {
                            let s = v.as_str().context("string")?;
                            ensure!(pn_model::colour_ids::known_drt(s), "drt must be {}", pn_model::colour_ids::DRTS.join("|"));
                            ensure!(s != "ocio" || !p.color.ocio_view.is_empty(), "drt ocio needs a view of a configuration: color_manage(op=ocio, config, display, view)");
                            p.color.drt = s.into()
                        }
                        "contrast" => p.color.contrast = between(v.as_f64().with_context(|| format!("{k}: expected a number, not {v}"))?, limits::CONTRAST, "contrast", "")?,
                        "monitor_lut" => {
                            for (who, l) in v.as_object().with_context(|| format!("monitor_lut: {{viewer?, feed?, scopes?, output?}}, each a LUT or \"\", not {v}"))? {
                                let l = l.as_str().with_context(|| format!("monitor_lut.{who}: a path, builtin:<id> or \"\", not {l}"))?;
                                let to = lut_id(l)?;
                                *p.color.monitor_lut_mut(who).with_context(|| format!("monitor_lut: {who} is none of viewer, feed, scopes, output"))? = to
                            }
                        }
                        "science" | "version" | "aces_output" => {}
                        "gamut_compress" => p.color.gamut_compress = v.as_bool().with_context(|| format!("{k}: true or false, not {v}"))?,
                        "broadcast_show" => p.color.broadcast_show = v.as_bool().with_context(|| format!("{k}: true or false, not {v}"))?,
                        "sdr_to_hdr" | "hdr_to_sdr" | "gamut_limit" | "white" | "broadcast_safe" => {
                            let of = super::objects::color_choice(k).unwrap_or(&[]);
                            let i = v.as_str().and_then(|s| of.iter().position(|o| *o == s)).with_context(|| format!("{k} must be {}, not {v}", of.join("|")))?;
                            let to = if i == 0 { String::new() } else { of[i].to_string() };
                            match k.as_str() {
                                "sdr_to_hdr" => p.color.sdr_to_hdr = to,
                                "hdr_to_sdr" => p.color.hdr_to_sdr = to,
                                "gamut_limit" => p.color.gamut_limit = to,
                                "broadcast_safe" => p.color.broadcast_safe = to,
                                _ => p.color.white = to,
                            }
                        }
                        "default" => p.color.defaults.mode = serde_json::from_value(v.clone()).context("managed|lut|bypass")?,
                        _ => bail!("unknown color setting '{k}'. Valid: working, output, peak_nits, paper_white, drt, contrast, science, version, aces_output, gamut_compress, gamut_limit, white, sdr_to_hdr, hdr_to_sdr, default, monitor_lut, broadcast_safe, broadcast_show"),
                    }
                }
            }
            "input" => {
                let mut ids: Vec<Id> = a.ids("ids", "media")?;
                if named.is_none() && a.str("space").is_some() {
                    let mut others: Vec<Id> = ids.iter().filter_map(|i| p.media.get(i)).flat_map(|m| crate::doubt::alike(p, m)).filter(|i| !ids.contains(i)).collect();
                    others.sort_unstable();
                    others.dedup();
                    if also {
                        ids.extend(&others);
                        joined = others
                    } else {
                        offered = others
                    }
                }
                let space = match a.str("space") {
                    None => None,
                    Some("auto") => Some(String::new()),
                    Some(s) => Some(crate::reasons::input_space(s)?.id.to_string()),
                };
                let closed_one = space.as_deref().is_some_and(|s| pc::closed(s).is_some());
                ensure!(its_lut.is_none() || closed_one, "lut goes with a space that has no published formula ({}); op=input_lut chooses one for the others", pc::UNPUBLISHED.iter().map(|u| u.id).collect::<Vec<_>>().join(", "));
                let full = a.str("range").map(|r| match r {
                    "video" => Some(false),
                    "full" => Some(true),
                    _ => None,
                });
                // a clip that is named is read so, and no other clip of its medium; the exposure belongs to the recording
                let mut lit = ids.clone();
                if let Some((seq, clips)) = &named {
                    let of = |p: &Project, c: Id| p.seq(*seq).and_then(|s| s.find(c)).filter(|f| f.0.kind == TrackKind::Video && f.2.kind == ClipKind::Media).map(|f| f.2.media);
                    let recorded: Vec<(Id, Id)> = clips.iter().filter_map(|c| Some((*c, of(p, *c)?))).collect();
                    ensure!(!recorded.is_empty() || !ids.is_empty(), "none of these clips shows a recording: {}", clips.iter().map(|c| cid(*c)).collect::<Vec<_>>().join(", "));
                    let rgb: Vec<Id> = recorded.iter().filter(|_| pn_model::actor() != "person" && full.flatten().is_some()).filter(|x| p.media.get(&x.1).is_some_and(|m| crate::applies::of_rgb(m))).map(|x| x.0).collect();
                    if !rgb.is_empty() {
                        let why = format!("range is of pictures in Y'CbCr, and those of {} are RGB", rgb.iter().map(|c| cid(*c)).collect::<Vec<_>>().join(", "));
                        ensure!(space.is_some() || rgb.len() < recorded.len() || !ids.is_empty(), "{why}; nothing was done");
                        crate::value::warn(format!("{why}: it was not set there"));
                    }
                    for (c, m) in &recorded {
                        crate::applies::check_media(p.media.get(m).context("no such media")?, "space")?;
                        let full = full.filter(|_| !rgb.contains(c));
                        if space.is_some() || full.is_some() {
                            let c = p.clip_mut(*seq, *c)?;
                            c.input.space = space.clone().unwrap_or(std::mem::take(&mut c.input.space));
                            c.input.full = full.unwrap_or(c.input.full);
                        }
                    }
                    lit.extend(recorded.iter().map(|x| x.1));
                }
                ensure!(!lit.is_empty(), "give ids (media) or clips");
                let was: Vec<(Id, String)> = ids.iter().filter_map(|i| Some((*i, p.media.get(i)?.color_space().to_string()))).collect();
                for id in &ids {
                    let m = p.media_mut(*id)?;
                    crate::applies::check_media(m, "space")?;
                    m.color_space_override = space.clone().unwrap_or(std::mem::take(&mut m.color_space_override));
                    m.range_override = full.unwrap_or(m.range_override);
                }
                if let Some(e) = a.f64("exposure") {
                    let e = between(e, limits::EXPOSURE, "exposure", "stops")?;
                    for id in lit {
                        crate::applies::check_media(p.media_mut(id)?, "space")?;
                        p.media_mut(id)?.exposure = e
                    }
                }
                if space.is_some() {
                    curves = closed::settle(p, &was, its_lut.as_deref());
                    if let Some((seq, clips)) = &named {
                        curves.extend(closed::settle_clips(p, *seq, clips, its_lut.as_deref())?)
                    }
                }
            }
            "rule_set" => {
                let k = a.need("match")?;
                let k = rule_match(k)?;
                let base = p.camera_rules.iter().find(|r| r.matches == k).map(|r| r.pipeline.clone()).unwrap_or_default();
                let pl = pipeline_from(a, base)?;
                rule = json!({"match": k, "values": &pl});
                match p.camera_rules.iter_mut().find(|r| r.matches == k) {
                    Some(r) => r.pipeline = pl,
                    None => p.camera_rules.push(CameraRule { matches: k, pipeline: pl }),
                }
            }
            _ => {
                let k = a.need("match")?;
                let n = p.camera_rules.len();
                p.camera_rules.retain(|r| r.matches != k && pc::find_space(k).is_none_or(|s| s.id != r.matches));
                ensure!(p.camera_rules.len() < n, "no rule for '{k}'")
            }
        }
        Ok(())
    })?;
    let info = if curves.is_empty() { info } else { with(info, json!({"curves": curves})) };
    let list = |v: &[Id]| v.iter().map(|i| mid(*i)).collect::<Vec<_>>();
    let info = match () {
        _ if also => with(info, json!({"alike": list(&joined)})),
        _ if !offered.is_empty() => with(info, json!({"as_uncertain": list(&offered), "note": "recordings of the same camera that were recognised as uncertainly: the same call with alike=true sets them too"})),
        _ => info,
    };
    // which rule, and what it says now
    Ok((if rule.is_null() { info } else { with(info, json!({"rule": rule})) }).into())
}
/// Those of a camera whose input is a guess, and what it may be.
fn doubtful(of: &[&MediaItem]) -> Value {
    let v: Vec<&&MediaItem> = of.iter().filter(|m| crate::doubt::unsure(m)).collect();
    v.first().map_or(Value::Null, |m| json!({"ids": v.iter().map(|m| mid(m.id)).collect::<Vec<_>>(), "likely": likely_json(m)}))
}
pub(super) fn likely_json(m: &MediaItem) -> Value {
    json!(crate::doubt::likely(m).iter().map(|d| json!({"space": d.id, "name": d.name})).collect::<Vec<_>>())
}
/// A person's choice for a recording, and the same choice for others right after it, are one step.
const SAME_CHOICE: &str = "pass:";
fn nits(v: &Value, what: &str, range: [f32; 2]) -> Result<f32> {
    let x = v.as_f64().with_context(|| format!("{what} must be a number of nits"))?;
    ensure!((range[0] as f64..=range[1] as f64).contains(&x), "{what} must be between {} and {} nits, not {x}", range[0], range[1]);
    Ok(x as f32)
}
/// A value inside its range, or why not.
pub(super) fn between(x: f64, range: [f32; 2], what: &str, unit: &str) -> Result<f32> {
    let unit = if unit.is_empty() { String::new() } else { format!(" {unit}") };
    ensure!((range[0] as f64..=range[1] as f64).contains(&x), "{what} must be {} to {}{unit}, not {x}", range[0], range[1]);
    Ok(x as f32)
}
/// How much of a LUT or a look.
pub(super) fn share(a: &Args, key: &str) -> Result<Option<f32>> {
    a.f64(key).map(|m| between(m, limits::MIX, key, "")).transpose()
}
/// Output space, and the display peak that goes with it: HDR has to know the display it is made for, SDR is defined for 100 nits. The caller is
/// told what else changed and why. `given`: the same call names a peak, which wins.
pub(super) fn set_output(c: &mut ColorSettings, id: String, given: bool) {
    let (tf, old) = (pc::space(&id).tf, c.peak_nits);
    c.output = id;
    let (peak, why) = match tf {
        pc::Transfer::Pq if old <= 100.0 => (1000.0, "PQ is absolute and HDR10 is mastered for displays of 1000 nits"),
        pc::Transfer::Hlg if old <= 100.0 => (1000.0, "the nominal display of HLG has 1000 nits (BT.2100)"),
        pc::Transfer::Pq | pc::Transfer::Hlg => return,
        _ => (100.0, "SDR is defined for 100 nits"),
    };
    if !given && peak != old {
        c.peak_nits = peak;
        crate::value::warn(format!("peak_nits went from {old} to {peak}: {why}; set peak_nits for another display"))
    }
}
/// Where LUTs go that were removed from the library: aside, not away.
fn removed_luts() -> std::path::PathBuf {
    support_dir().join("LUTs/.Removed")
}
fn lut_remove(app: &App, a: &Args) -> Result<Out> {
    let paths = a.strings("paths");
    ensure!(!paths.is_empty(), "'paths' is required");
    let root = support_dir().join("LUTs");
    let p = app.project();
    let mut out = vec![];
    for s in &paths {
        let f = abs_path(s);
        let rel = f.strip_prefix(&root).ok().filter(|r| !r.starts_with(".Removed")).with_context(|| format!("{} is not in Pounce's library ({}); it belongs to another application or to you", f.display(), root.display()))?;
        ensure!(f.is_file(), "there is no file {}", f.display());
        // (a link in the library leads to what belongs to somebody else)
        ensure!(f.parent().and_then(|d| d.canonicalize().ok()).zip(root.canonicalize().ok()).is_some_and(|(d, r)| d.starts_with(r)), "{} lies behind a link that leads out of Pounce's library", f.display());
        let to = removed_luts().join(rel);
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d)?
        }
        let to = pn_engine::job::free_path(&to);
        sys::rename_new(&f, &to)?;
        let path = f.to_string_lossy().into_owned();
        let pl = |x: &ColorPipeline| x.lut == path || x.look == path;
        let g = |g: &Grade| pl(&g.pipeline) || g.nodes.iter().any(|n| n.lut == path);
        let clips = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| t.clips.iter()).filter(|c| c.grade.as_deref().is_some_and(g)).count();
        let others = p.media.values().filter(|m| pl(&m.pipeline)).count() + p.camera_rules.iter().filter(|r| pl(&r.pipeline)).count() + pl(&p.color.defaults) as usize;
        out.push(json!({"path": path, "kept_at": to, "used_by_clips": clips, "used_by_media_and_rules": others}));
    }
    app.engine.looks.refresh(&p);
    Ok(json!({"removed": out}).into())
}
fn lut_restore(app: &App, a: &Args) -> Result<Out> {
    // links to folders are left where they are: they may lead back, and what they lead to was not removed
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let mut todo = vec![d.to_path_buf()];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                match e.file_type() {
                    Ok(t) if t.is_dir() => todo.push(p),
                    Ok(t) if t.is_symlink() && p.is_dir() => {}
                    _ => out.push(p),
                }
            }
        }
    }
    let (root, aside) = (support_dir().join("LUTs"), removed_luts());
    let want: Vec<std::path::PathBuf> = a.strings("paths").iter().map(|s| abs_path(s)).collect();
    let mut all = vec![];
    walk(&aside, &mut all);
    let mut out = vec![];
    for f in all {
        let Ok(rel) = f.strip_prefix(&aside) else { continue };
        let home = root.join(rel);
        if !want.is_empty() && !want.contains(&home) && !want.contains(&f) {
            continue;
        }
        if let Some(d) = home.parent() {
            std::fs::create_dir_all(d)?
        }
        let home = pn_engine::job::free_path(&home);
        sys::rename_new(&f, &home)?;
        out.push(home);
    }
    ensure!(want.is_empty() || !out.is_empty(), "none of these was removed");
    app.engine.looks.refresh(&app.project());
    Ok(json!({"restored": out}).into())
}
pub(super) fn lut(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "list" => {
            let t = a.str("text").unwrap_or("").to_ascii_lowercase();
            let ok = |s: &str| t.is_empty() || s.to_ascii_lowercase().contains(&t);
            let p = app.project();
            let media = match a.get("clip") {
                Some(_) => {
                    let seq = app.seq(a)?;
                    seq.clip(a.clip("clip", app, &seq)?).and_then(|c| p.media.get(&c.media).cloned())
                }
                None => None,
            };
            let fits = |id: &str, mut o: Value| -> Value {
                o["expects"] = json!(pc::looks::input(id));
                if let Some(m) = &media {
                    o["fits"] = json!(crate::look_space::fits(&p, m, id))
                }
                o
            };
            return Ok(json!({"looks": pc::looks::LOOKS.iter().filter(|l| ok(l.id) || ok(l.en) || l.zh.contains(&t)).map(|l| fits(l.id, json!({"lut": format!("builtin:{}", l.id), "name": l.en, "name_zh": l.zh, "group": l.group}))).collect::<Vec<_>>(), "camera_to_rec709": pc::SPACES.iter().filter(|s| s.cat == pc::Category::Camera && ok(s.id)).map(|s| fits(&format!("{}_to_rec709", s.id), json!({"lut": format!("builtin:{}_to_rec709", s.id), "name": format!("{} → Rec.709", s.name)}))).collect::<Vec<_>>(), "files": lut_files(app).iter().filter(|p| ok(&p.to_string_lossy())).take(300).map(|p| json!({"lut": p, "name": p.file_stem().map(|s| s.to_string_lossy().into_owned())})).collect::<Vec<_>>(), "library": library_dirs(&app.project().lut_dirs)}).into());
        }
        "info" => {
            let id = lut_at(a.need("lut")?)?;
            let l = pn_render::luts::LutStore::global().lut(&id)?;
            let note = if id.starts_with("builtin:") { None } else { pc::Lut::load_noted(std::path::Path::new(&id))?.1 };
            let g = |v: f32| l.sample([v; 3]);
            let origin = if id.starts_with("builtin:") { Value::Null } else { let f = pn_engine::looks::LutFile::read(std::path::Path::new(&id)); json!({"origin": f.origin, "known_as": f.known.map(|k| k.name), "input": f.input}) };
            return Ok(json!({"lut": id, "file": origin, "title": l.title, "size_3d": l.n, "size_1d": l.shaper.len(), "domain": [l.min, l.max], "note": note, "maps": {"0.0": g(0.0), "0.18": g(0.18), "0.41": g(0.41), "0.5": g(0.5), "1.0": g(1.0)}}).into());
        }
        "import" => {
            let dst = support_dir().join("LUTs");
            std::fs::create_dir_all(&dst)?;
            let mut done = vec![];
            let mut bad = vec![];
            for s in a.strings("paths") {
                let p = abs_path(&s);
                let folder = p.is_dir();
                let files: Vec<std::path::PathBuf> =
                    if folder { std::fs::read_dir(&p)?.flatten().map(|e| e.path()).collect() } else { vec![p.clone()] };
                let before = done.len() + bad.len();
                if folder && pn_model::actor() != "person" {
                    // a folder is its files; what lies deeper is said
                    let is = |f: &std::path::Path| ["cube", "3dl", "spi3d", "spi1d"].contains(&file_ext(&f.to_string_lossy()).as_str());
                    let deep: Vec<String> = files.iter().filter(|f| f.is_dir()).filter_map(|d| Some((d, std::fs::read_dir(d).ok()?.flatten().filter(|e| is(&e.path())).count()))).filter(|x| x.1 > 0).map(|(d, n)| format!("{} ({n})", file_name(&d.to_string_lossy()))).collect();
                    if !deep.is_empty() {
                        crate::value::warn(format!("LUTs in folders of {} were not imported: {}; give those folders too", p.display(), deep.iter().take(6).cloned().collect::<Vec<_>>().join(", ")))
                    }
                }
                for f in files {
                    life::check()?;
                    if !pc::lut_text::FILES.contains(&file_ext(&f.to_string_lossy()).as_str()) {
                        // what else lies in a folder was not asked for; a file that was named is answered for
                        if !folder {
                            bad.push(json!({"file": f, "error": format!("not a LUT: {} are read", pc::lut_text::FILES.map(|e| format!(".{e}")).join(", "))}))
                        }
                        continue;
                    }
                    match pc::Lut::load(&f) {
                        Ok(_) => {
                            // another LUT with the same name is not written over
                            let same = |t: &std::path::Path| pn_base::bounded::read(t, pc::lut::MOST).ok() == pn_base::bounded::read(&f, pc::lut::MOST).ok();
                            let t = dst.join(f.file_name().unwrap());
                            // one that is in the library is not copied onto itself
                            if !same(&t) {
                                done.push(write_output(&t, &pn_base::bounded::read(&f, pc::lut::MOST)?, Taken::Number)?);
                                crate::makers::file_kept("LUTs", &done[done.len() - 1], &[]);
                                life::did(|| format!("{} was imported", done[done.len() - 1].display()))
                            } else {
                                done.push(t)
                            }
                        }
                        Err(e) => bad.push(json!({"file": f, "error": format!("{e:#}")})),
                    }
                }
                if folder && before == done.len() + bad.len() {
                    crate::value::warn(format!("there is no LUT in {} (.cube, .3dl, .spi3d, .spi1d)", p.display()))
                }
            }
            return Ok(json!({"imported": done, "failed": bad}).into());
        }
        "remove" => return lut_remove(app, a),
        "restore" => return lut_restore(app, a),
        "export" => return export(app, c, a),
        "convert" => return luts::convert(app, a),
        "missing" => return luts::missing_list(app),
        "relink" => return luts::relink(app, a),
        "preview" => return luts::preview(app, c, a),
        _ => {}
    }
    let seq = app.seq(a)?;
    let id = lut_id(a.str("lut").unwrap_or(""))?;
    let mix = share(a, "mix")?.unwrap_or(1.0);
    let at = node_address(app, &seq, a)?;
    if (a.get("targets").is_some() || at.is_some() && a.str("stage") != Some("camera")) && a.op() == "apply" {
        let t = node_targets(app, &seq, a)?;
        let (_, info) = app.mutate(a, "LUT", |p| {
            for (owner, n) in &t {
                ed::mutate_graph(p, seq.id, *owner, *n, |g| {
                    let nid = if *n == 0 { g.output } else { *n };
                    let x = crate::there::node(g, nid)?;
                    (x.lut, x.lut_mix) = (id.clone(), mix);
                    Ok(())
                })?
            }
            Ok(())
        })?;
        let owners: Vec<Id> = t.iter().map(|x| x.0).collect();
        crate::look_space::say(app, seq.id, &owners);
        return Ok(info.into());
    }
    let clips = crate::applies::pictures(&seq, a.need_clips("clips", app, &seq)?)?;
    let node = if at.is_some() { None } else { a.opt_id("node")? };
    let op = a.op();
    if op == "look" || op == "apply" && a.str("stage") == Some("camera") {
        unseen(&seq, &clips, &id, if op == "look" { "a look" } else { "a camera LUT" })
    }
    let (_, info) = app.mutate(a, "LUT", |p| {
        for c in &clips {
            ed::mutate_grade(p, seq.id, *c, |g| {
                match op {
                    "look" => {
                        g.pipeline.look = id.clone();
                        g.pipeline.look_mix = mix
                    }
                    "clear" => {
                        for n in &mut g.nodes {
                            n.lut.clear()
                        }
                        g.pipeline = ColorPipeline::default()
                    }
                    _ if a.str("stage") == Some("camera") => {
                        ensure!(!id.is_empty(), "lut is required");
                        g.pipeline.mode = PipelineMode::Lut;
                        g.pipeline.lut = id.clone();
                        g.pipeline.lut_mix = mix;
                        if let Some(s) = a.str("lut_input") {
                            g.pipeline.lut_input = pc::find_space(s).context("unknown lut_input space")?.id.into()
                        }
                    }
                    _ => {
                        let nid =
                            node.unwrap_or_else(|| g.nodes.iter().rev().find(|n| n.kind == NodeType::Corrector && !ed::is_cover(n)).map(|n| n.id).unwrap_or(0));
                        let n = crate::there::node(g, nid)?;
                        n.lut = id.clone();
                        n.lut_mix = mix
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    })?;
    crate::look_space::say(app, seq.id, &clips);
    Ok(info.into())
}
/// Looks and camera LUTs are of recordings: clips that show none, where nothing is seen of it, are named.
fn unseen(seq: &Sequence, clips: &[Id], lut: &str, what: &str) {
    let v: Vec<String> = clips.iter().filter(|c| seq.clip(**c).is_some_and(|c| c.kind != ClipKind::Media)).map(|c| cid(*c)).collect();
    if !lut.is_empty() && !v.is_empty() && pn_model::actor() != "person" {
        crate::value::warn(format!("{what} is of recordings and is not seen on {}: lut(op=apply, clips, lut) puts it into a node", v.join(", ")))
    }
}
/// Bake the clip's camera -> display transform including pixel-wise grade by rendering an identity lattice through the real GPU pipeline.
fn export(app: &App, ctx: &Ctx, a: &Args) -> Result<Out> {
    use super::lut_table as table;
    let seq = app.seq(a)?;
    let c = seq.clip(a.clip("clip", app, &seq)?).unwrap().clone();
    let n = a.i64("size").unwrap_or(65) as usize;
    let space = a.str("space");
    let shaper = a.bool("shaper").unwrap_or(false);
    leaves::luts_are_there(&app.project(), &c)?;
    let (bare, mut left) = leaves::of_lut(&app.project(), &seq, &c);
    crate::makers::look_of(&app.project(), &c);
    let input = app.project().read_by(&c).map(|m| m.color_space().to_string());
    let output = match space {
        None | Some("display") => None,
        Some("log") => {
            let id = input.as_deref().unwrap_or_default();
            ensure!(pc::find_space(id).is_some_and(|d| d.space.scene_referred()), "clip:{} is read as {id}, which is made for a display and no log: space takes display or the name of a colour space", c.id);
            Some(id.to_string())
        }
        Some(s) => {
            let all = pc::spaces();
            Some(pc::find_space(s).with_context(|| format!("space: there is no colour space '{s}'. Similar: {}; or display, log", crate::nearest(s, all.iter().map(|d| d.id)).join(", ")))?.id.to_string())
        }
    };
    let path = crate::files::target(a, &pc::lut_text::WRITTEN)?;
    let out = output.clone().unwrap_or_else(|| app.project().color_of(&seq).output.clone());
    let space_of_it = pc::space(&out);
    let shown = app.project().color_of(&seq).output.clone();
    // (the window has the name of the task and how far it is; the words are for who reads English)
    let told = |p: f64, what: &str| (ctx.progress)(p, if ctx.actor == "person" { "" } else { what });
    let through = output.is_some() && space_of_it.scene_referred();
    // (measured on the codes of the footage: random colours are colours that the source can hold)
    let of = table::recorded(input.as_deref().unwrap_or_default());
    // (a table is fitted where a rendering for a display rolls off into white and black, and behind curves; one for log monitoring holds the graded log at its points, and a plain conversion is
    // exact there)
    let fitted = shaper || !through && app.project().color.drt != "none";
    let ask = table::Ask { n, shaper, plain: !fitted || through && !space_of_it.tf.is_log(), of };
    // how it is seen: a table that holds scene light (log, for a monitor that converts by itself) and the grade rendered to the same codes through the conversion of those codes as Pounce makes
    // it, without a grade
    let seen = |wait: &Arc<table::Wait>| {
        let eye = table::Eye {
            lab: crate::difference::Lab::of(if through { &shown } else { &out }),
            through: through.then(|| {
                let mut k = bare.clone();
                (k.grade, k.input.space) = (None, out.clone());
                table::Codes::new(app, &seq, &k, None, wait)
            }),
            signal: through && (space_of_it.tf.signal() || space_of_it.tf == pc::Transfer::Hlg),
            wait: wait.clone(),
        };
        (table::Codes::new(app, &seq, &bare, output.as_deref(), wait), eye)
    };
    let m = table::made(seen, ask, &c.name, &told, ctx.cancelled)?;
    // (a hundredth part more than was found, and rounded up: another search, and a picture in half floats, find a little more than this one)
    let most = m.off.map(|o| o.worst as f64 * 1.01);
    let [tetrahedra, cubes] = most.map(|x| (x * 100.0).ceil() / 100.0);
    let notes = [format!("Off the grade by at most dE2000 {tetrahedra:.2} read in tetrahedra, {cubes:.2} read in cubes (trilinear)")];
    ensure!(!(ctx.cancelled)(), "cancelled: no LUT was written");
    crate::files::put(app, a, &path, m.lut.write_noted(&file_ext(&path.to_string_lossy()), &notes)?.as_bytes())?;
    let mut o = json!({"path": path, "size": n, "shaper": shaper, "input": input, "output": out});
    let r = |x: f64, k: f64| (x * k).round() / k;
    let code = |c: [f32; 3]| c.map(|v| r(v as f64, 1e4));
    // (codes: of each channel, where the colours that were measured begin and end)
    o["de2000"] = json!({"worst": tetrahedra, "mean": r(m.mean, 1000.0), "colours": m.colours, "at": code(m.off[0].at), "codes": of.map(|v| r(v as f64, 1e6)), "read": "tetrahedra", "in_cubes": {"worst": cubes, "at": code(m.off[1].at)}});
    if through {
        o["de2000"]["seen"] = json!(shown)
    }
    if tetrahedra > 1.0 {
        left.far(n, most[0])
    }
    left.tell(&mut o);
    Ok(o.into())
}
/// With the layers of a grade, from below, where it has some.
fn layered(mut o: Value, g: Option<&Grade>) -> Value {
    if let Some(g) = g.filter(|g| !g.layers.is_empty()) {
        o["layers"] = json!(g.layers)
    }
    o
}
fn node_json(n: &Node) -> Value {
    // (in the numbers that are spoken, G-52a)
    let mut values = n.params.to_view(n.schema(), None);
    pn_model::spoken::show_view(n.schema().id, &mut values);
    let mut o = json!({"id": n.id, "type": n.kind, "inputs": n.inputs, "values": values});
    if !n.label.is_empty() {
        o["label"] = json!(n.label)
    }
    if n.color != LabelColor::None {
        o["label_color"] = json!(n.color)
    }
    if !n.enabled {
        o["enabled"] = json!(false)
    }
    if n.curves != Curves::default() {
        o["curves"] = serde_json::to_value(&n.curves).unwrap_or_default()
    }
    if !n.warp.is_empty() {
        o["warp"] = json!(n.warp)
    }
    if !n.shapes.is_empty() {
        o["curve_keys"] = json!(n.shapes.len())
    }
    if !n.windows.is_empty() {
        o["windows"] = json!(n.windows.iter().map(|w| json!({"id": w.id, "shape": w.kind, "invert": w.invert, "combine": w.op, "values": w.params.to_view(schemas::window(), None), "points": w.points.len()})).collect::<Vec<_>>())
    }
    if !n.lut.is_empty() {
        o["lut"] = json!(n.lut);
        o["lut_mix"] = json!(n.lut_mix)
    }
    if n.key_in != 0 {
        o["key_in"] = json!(n.key_in)
    }
    if n.inside != 0 {
        o["inside"] = json!(n.inside)
    }
    if n.kind == NodeType::Compound {
        o["output"] = json!(n.output)
    }
    if !n.fx.is_empty() {
        o["fx"] = json!(n.fx)
    }
    if !n.strokes.is_empty() {
        o["strokes"] = json!(n.strokes.iter().map(|s| json!({"sub": s.sub, "colors": s.colors.len()})).collect::<Vec<_>>())
    }
    if !n.shared.is_empty() {
        o["shared"] = json!(if n.locked { "locked" } else { "unlocked" })
    }
    o
}
/// Grades that were made in another working space: their numbers stay, their pictures do not.
pub(crate) fn another_space(before: &Project, after: &Project) -> Vec<String> {
    if before.color.working == after.color.working || pn_model::actor() == "person" {
        return vec![];
    }
    let n = after.sequences.values().flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).filter(|c| leaves::graded(after, c)).count();
    if n == 0 {
        return vec![];
    }
    vec![format!("{n} graded clip{} in {} now and {} made in {}: the numbers stay, the pictures change", if n == 1 { " works" } else { "s work" }, after.color.working, if n == 1 { "was" } else { "were" }, before.color.working)]
}
/// The group of a clip with the nodes that grade the clip before and after its own.
fn group_json(p: &Project, c: &Clip) -> Value {
    let Some(g) = p.groups.iter().find(|g| c.group != 0 && g.id == c.group) else { return Value::Null };
    let side = |x: &Option<Arc<Grade>>| x.as_ref().map(|x| x.nodes.iter().map(|n| { let mut o = node_json(n); o["address"] = json!(format!("node:group:{}/{}", g.id, n.id)); o }).collect::<Vec<_>>()).unwrap_or_default();
    let mut o = json!({"group": format!("group:{}", g.id), "name": g.name, "before": side(&g.pre), "after": side(&g.post)});
    // whose grade it is too
    let mut u = crate::shared::users(p, g.id);
    u.iter_mut().for_each(|x| x.2.retain(|i| *i != c.id));
    u.retain(|x| !x.2.is_empty());
    if !u.is_empty() {
        o["shared_with"] = json!(u.iter().map(|x| json!({"timeline": format!("timeline:{}", x.0), "name": x.1, "clips": x.2.len()})).collect::<Vec<_>>())
    }
    o
}
fn grade(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    // (it says itself which timelines it is about)
    if a.op() == "trace" {
        return super::trace::trace(app, c, a);
    }
    if a.op() == "before_after" {
        return super::before_after::run(app, c, a);
    }
    let seq = app.seq(a)?;
    let sid = seq.id;
    let op = a.op();
    let p0 = app.project();
    if op == "get" {
        // the graphs of a group or of the timeline, by the addresses grade_node takes
        if let Some(who) = a.str("clip").or(a.get("clips").and_then(|v| v.as_array()).filter(|v| v.len() == 1).and_then(|v| v[0].as_str())).filter(|s| s.starts_with("group:") || s.starts_with("timeline:")) {
            let id = parse_id(who).with_context(|| format!("bad address '{who}'"))?;
            let graphs: Vec<(&str, &std::sync::Arc<Grade>)> = if who.starts_with("group:") {
                let g = p0.groups.iter().find(|g| g.id == id).with_context(|| format!("no {who}. Groups: {}", p0.groups.iter().map(|g| format!("group:{} {}", g.id, g.name)).collect::<Vec<_>>().join(", ")))?;
                g.pre.iter().map(|g| ("before", g)).chain(g.post.iter().map(|g| ("after", g))).collect()
            } else {
                let s = p0.seq(id).with_context(|| format!("no {who}"))?;
                s.grade.iter().map(|g| ("timeline", g)).collect()
            };
            return Ok(json!({"grades": graphs.iter().map(|(side, g)| layered(json!({"owner": who, "side": side, "output_node": g.output, "nodes": g.nodes.iter().map(|n| { let mut o = node_json(n); o["address"] = json!(format!("node:{id}/{}", n.id)); o }).collect::<Vec<_>>()}), Some(g))).collect::<Vec<_>>()}).into());
        }
        let v = if a.get("clip").is_some() { vec![a.clip("clip", app, &seq)?] } else { a.need_clips("clips", app, &seq)? };
        return Ok(json!({"grades": v.iter().filter_map(|i| seq.clip(*i)).map(|c| { let m = p0.read_by(c); layered(json!({"clip": cid(c.id), "name": c.name, "space": m.as_ref().map(|m| m.color_space().to_string()), "pipeline": p0.resolve_pipeline(c.grade.as_deref(), m.as_deref()), "output_node": c.grade.as_ref().map(|g| g.output), "nodes": c.grade.as_ref().map(|g| g.nodes.iter().map(node_json).collect::<Vec<_>>()).unwrap_or_default(), "versions": c.versions.len(), "group": group_json(&p0, c), "wrong_space": crate::look_space::of_clip(&p0, &seq, c.id)}), c.grade.as_deref()) }).collect::<Vec<_>>()}).into());
    }
    if op == "cdl_export" {
        let mut cl = crate::applies::pictures(&seq, a.need_clips("clips", app, &seq)?)?;
        cl.sort_by_key(|i| seq.clip(*i).map(|c| c.start));
        let of: Vec<(&ClipRef, (Option<String>, pc::cdl::Cdl))> = cl.iter().filter_map(|i| seq.clip(*i)).map(|c| (c, leaves::cdl(&p0, c))).collect();
        let mut list: Vec<(String, pc::cdl::Cdl)> = of.iter().map(|(c, x)| (c.name.clone(), x.1)).collect();
        // in the order of the timeline, as they are read again
        let renamed = pc::cdl::unique(&mut list);
        let path = abs_path(a.need("path")?);
        let text = match file_ext(&path.to_string_lossy()).as_str() {
            "ccc" => pc::cdl::write_ccc(&list),
            "cc" => {
                ensure!(list.len() == 1, "a .cc file holds one correction, not {}: name one clip, or write .ccc or .cdl", list.len());
                list[0].1.to_cc(&list[0].0)
            }
            _ => pc::cdl::write_cdl(&list),
        };
        of.iter().for_each(|x| crate::makers::look_of(&p0, x.0));
        crate::files::put(app, a, &path, text.as_bytes())?;
        let mut o = json!({"path": path, "count": list.len()});
        // which node each correction is of; null: nothing grades the clip
        o["taken"] = json!(of.iter().take(60).map(|(c, x)| json!({"clip": cid(c.id), "node": x.0})).collect::<Vec<_>>());
        if !renamed.is_empty() {
            let some = renamed.iter().take(12).map(|(a, b)| format!("'{a}' is '{b}'")).collect::<Vec<_>>().join(", ");
            crate::value::warn(format!("{} clips have the name of another one; a file holds each name once, in the order of the clips: {some}{}", renamed.len(), if renamed.len() > 12 { ", ..." } else { "" }))
        }
        if of.len() > 60 {
            o["taken_more"] = json!(of.len() - 60)
        }
        leaves::of_cdl(&p0, &seq, &of.iter().map(|x| x.0).collect::<Vec<_>>()).tell(&mut o);
        return Ok(o.into());
    }
    match op {
        "chart" => return chart::run(app, a, &seq),
        "amf_export" => return amf::export(app, a, &seq),
        "amf_import" => return amf::import(app, a, &seq),
        _ => {}
    }
    if op == "copy" {
        let id = a.clip("clip", app, &seq)?;
        app.set_clipboard(
            json!({"pounce": "grade", "by": colour_makers(&p0, &seq, id), "minor": pn_model::FORMAT_MINOR, "origin": origin_of(&seq, id), "grade": seq.clip(id).and_then(|c| c.grade.clone()).map(|g| apart(&p0).grade(&g, Some(id)).write(|| serde_json::to_value(&*g).unwrap()))}),
        );
        if let Some(c) = seq.clip(id) {
            leaves::group_is_not_taken(&p0, c, "what was copied are")
        }
        return Ok(json!({"copied": cid(id)}).into());
    }
    // (the clips of it are other ones than that of its node)
    if op == "ripple" {
        return super::grade_ripple::ripple(app, a, &seq);
    }
    let at = node_address(app, &seq, a)?;
    match op {
        "save" => return save_grade(app, a, &seq),
        "saved" => return Ok(json!({"saved": saved_grades(), "folder": grades_dir()}).into()),
        "saved_remove" => {
            let p = saved_path(a.need("path")?)?;
            let root = grades_dir();
            p.strip_prefix(&root).ok().filter(|r| !r.starts_with(".Removed")).with_context(|| format!("{} is not in Pounce's library of grades ({})", p.display(), root.display()))?;
            return Ok(json!({"removed": p, "kept_at": put_aside(&p)?}).into());
        }
        "set_curve" if a.get("targets").is_some() || at.is_some() => return set_curves(app, a, &seq),
        "reset" if at.is_some() => {
            let (owner, n) = graph_args(app, a, &seq)?;
            let n = n.context("node is required")?;
            let (_, info) = app.mutate(a, "Reset node", |p| ed::mutate_graph(p, sid, owner, n, |g| reset_node(g, n, seq.album)))?;
            return Ok(info.into());
        }
        _ => {}
    }
    if op == "auto" {
        return view::auto_grade(app, c, a, &seq);
    }
    if op == "match" {
        return view::match_grade(app, c, a, &seq);
    }
    if op == "warp" {
        return super::warp::run(app, a);
    }
    if op == "pick" {
        let (owner, node) = graph_args(app, a, &seq)?;
        return crate::key_pick::pick(app, a, &seq, owner, node);
    }
    if op.starts_with("pick_") {
        let (owner, node) = graph_args(app, a, &seq)?;
        return pickers::pick(app, a, &seq, owner, node);
    }
    // whatever else an operation does with a clip, an address of one of its nodes names the clip
    let clips = match at {
        Some((owner, _)) => {
            ensure!(seq.clip(owner).is_some(), "grade(op={op}) works on clips, not on the grade of a timeline or a group");
            vec![owner]
        }
        None if a.get("clips").is_some() => a.need_clips("clips", app, &seq)?,
        None => vec![a.clip("clip", app, &seq)?],
    };
    let clips = crate::applies::pictures(&seq, clips)?;
    let node = if at.is_some() { None } else { a.opt_id("node")? };
    let (mut carried, mut beside) = (vec![], vec![]);
    // a grade, and where its keyframes count from
    let src: Option<(Grade, Option<Time>)> = if op == "load" {
        let path = match memory(a)? {
            Some(n) => Some(memory_path(n)).filter(|p| p.exists()).with_context(|| format!("memory {n} is empty: grade(op=save, clip, memory={n}) keeps a grade in it"))?,
            None => saved_path(a.need("path")?)?,
        };
        // (what is made of a look of the library is also of the agents who made it)
        crate::makers::file_used("Grades", &path);
        let space = pn_base::bounded::text(&path, pn_base::bounded::DOCUMENT).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v["working"].as_str().map(String::from));
        if let Some(s) = space.filter(|s| *s != p0.color.working && pn_model::actor() != "person") {
            crate::value::warn(format!("this grade was saved in a project that works in {s}, this one works in {}: the numbers are taken, the picture is another", p0.color.working))
        }
        let (_, g, spaces) = load_grade(&path, &p0)?;
        (carried, beside) = (spaces, saved_effects(&path));
        Some((g, None))
    } else if op == "apply" {
        Some(match a.get("from") {
            Some(_) => {
                let c = seq.clip(a.clip("from", app, &seq)?).cloned();
                if let Some(c) = &c {
                    leaves::group_is_not_taken(&p0, c, "what is applied are")
                }
                let g = c.as_ref().and_then(|c| c.grade.as_deref().cloned()).context("the source clip has no grade")?;
                (g, c.map(|c| c.key_origin))
            }
            None => {
                let c = app.clipboard();
                let mut g: Grade = serde_json::from_value(c["grade"].clone()).context("no grade copied; use grade(op=copy) first or pass from")?;
                crate::value::pasted(&c);
                of_04(g.nodes.iter_mut(), &p0);
                (g, c["origin"].as_i64().map(Time))
            }
        })
    } else {
        None
    };
    let taken = std::cell::RefCell::new(vec![]);
    let (_, info) = app.mutate(a, &format!("Grade {}", op.replace('_', " ")), |p| {
        taken.borrow_mut().clear();
        if let (Some((g, _)), "load") = (&src, op) {
            crate::spaces_came::with_grade(p, g, &carried)
        }
        for id in &clips {
            match op {
                "apply" | "load" => {
                    let (g, from) = src.as_ref().context("nothing to apply")?;
                    super::photo::copy::dress(p, sid, &[*id], g, *from)?;
                    if !beside.is_empty() {
                        super::photo::copy::dress_effects(p, sid, *id, &beside)?
                    }
                }
                "reset" => match node {
                    Some(n) => ed::mutate_grade(p, sid, *id, |g| reset_node(g, n, seq.album))?,
                    None => ed::reset_grade(p, sid, *id)?,
                },
                "disable" => ed::mutate_grade(p, sid, *id, |g| {
                    g.switch_off();
                    Ok(())
                })?,
                "enable" if p.seq(sid).and_then(|s| s.clip(*id)).is_some_and(|c| c.grade.is_some()) => {
                    ed::mutate_grade(p, sid, *id, |g| {
                        said_on(*id, g);
                        Ok(())
                    })?
                }
                // a clip without a grade has nothing to bring back
                "enable" => (),
                "set_curve" => {
                    let kinds = curve_kinds(a)?;
                    let pts = curve_points(a)?;
                    let t = key_at(app, a, &seq, *id)?;
                    ed::mutate_grade(p, sid, *id, |g| {
                        let nid = node.unwrap_or(g.nodes[0].id);
                        let x = crate::there::node(g, nid)?;
                        super::shape_keys::change_curves(x, t, &|c| kinds.iter().for_each(|k| *c.get_mut(*k) = pts.clone()))
                    })?
                }
                "look" => {
                    let l = lut_id(a.str("lut").or(a.str("look")).unwrap_or(""))?;
                    unseen(&seq, &[*id], &l, "a look");
                    let mix = share(a, "mix")?.or(share(a, "look_mix")?).unwrap_or(1.0);
                    ed::mutate_grade(p, sid, *id, |g| {
                        g.pipeline.look = l.clone();
                        g.pipeline.look_mix = mix;
                        Ok(())
                    })?
                }
                "pipeline" => ed::mutate_grade(p, sid, *id, |g| {
                    g.pipeline =
                        pipeline_from(a, if a.str("mode") == Some("inherit") { ColorPipeline::default() } else { g.pipeline.clone() })?;
                    Ok(())
                })?,
                "cdl_set" => {
                    // three numbers each, the schema says so
                    let v = |k: &str, d: f64| -> [f64; 3] { a.list(k).iter().filter_map(Value::as_f64).collect::<Vec<_>>().try_into().unwrap_or([d; 3]) };
                    let c = pc::cdl::Cdl {
                        slope: v("slope", 1.0),
                        offset: v("offset", 0.0),
                        power: v("power", 1.0),
                        sat: a.f64("sat").unwrap_or(1.0),
                    };
                    set_cdl(p, sid, *id, &c)?
                }
                "cdl_import" => {
                    let list = pc::cdl::parse(&pn_base::bounded::text(&abs_path(a.need("path")?), pn_base::bounded::DOCUMENT)?)?;
                    let name = p.seq(sid).and_then(|s| s.clip(*id)).map(|c| c.name.clone()).unwrap_or_default();
                    // the correction of that name, or the only one that there is
                    let own: Vec<_> = list.iter().filter(|l| l.0 == name).collect();
                    let c = match (&own[..], &list[..]) {
                        ([_], _) => which(&list, &seq, &clips, *id, &name)?,
                        ([], [c]) => c,
                        ([], _) => bail!("the file has {} corrections ({}) and none is called like clip:{id} '{name}': give the clip the name of one, or a file with one correction", list.len(), list.iter().take(12).map(|l| format!("'{}'", l.0)).collect::<Vec<_>>().join(", ")),
                        _ => bail!("the file has {} corrections called '{name}', which one clip:{id} gets cannot be told", own.len()),
                    };
                    taken.borrow_mut().push(json!({"clip": cid(*id), "correction": c.0}));
                    set_cdl(p, sid, *id, &c.1)?
                }
                _ => bail!("unknown op {op}"),
            }
        }
        Ok(())
    })?;
    if matches!(op, "apply" | "load" | "reset" | "cdl_set" | "cdl_import") && node.is_none() {
        leaves::group_goes_on(&app.project(), &clips)
    }
    if matches!(op, "look" | "pipeline" | "apply" | "load") {
        crate::look_space::say(app, sid, &clips)
    }
    let mut o = info;
    let taken = taken.into_inner();
    if !taken.is_empty() {
        o["taken"] = json!(taken[..taken.len().min(60)])
    }
    Ok(o.into())
}
/// The correction of a clip whose name several clips have: the second of a name has a number behind it, in the order of the timeline.
fn which<'a>(list: &'a [(String, pc::cdl::Cdl)], seq: &Sequence, clips: &[Id], id: Id, name: &str) -> Result<&'a (String, pc::cdl::Cdl)> {
    let mut all: Vec<&Clip> = seq.video.iter().flat_map(|t| &t.clips).map(|c| &**c).collect();
    all.sort_by_key(|c| c.start);
    let numbered = |l: &str| l.strip_prefix(name)?.strip_prefix(' ')?.parse::<u32>().ok().filter(|n| *n > 1 && !all.iter().any(|c| *c.name == *l));
    let mut family: Vec<(u32, &(String, pc::cdl::Cdl))> = list.iter().filter_map(|l| if l.0 == name { Some((1, l)) } else { Some((numbered(&l.0)?, l)) }).collect();
    family.sort_by_key(|x| x.0);
    let same: Vec<Id> = all.iter().filter(|c| *c.name == *name).map(|c| c.id).collect();
    let chosen: Vec<Id> = same.iter().copied().filter(|i| clips.contains(i)).collect();
    let of = if family.len() == 1 { return Ok(family[0].1) } else if chosen.len() == family.len() { &chosen } else { &same };
    let at = of.iter().position(|i| *i == id).filter(|_| of.len() == family.len());
    at.map(|k| family[k].1).with_context(|| {
        let names: Vec<String> = family.iter().take(12).map(|x| format!("'{}'", x.1.0)).collect();
        format!("the file has {} corrections for clips called '{name}' ({}), one for each in the order of the timeline, and there are {}: which one clip:{id} gets cannot be told; give {} clips of that name", family.len(), names.join(", "), of.len(), family.len())
    })
}
/// The whole grade of a clip on again; what had no memory of a `disable` is said.
fn said_on(clip: Id, g: &mut Grade) {
    let known = g.off;
    let on = g.switch_on();
    let list = |v: &mut dyn Iterator<Item = Id>| v.map(|n| format!("node:{clip}/{n}")).collect::<Vec<_>>().join(", ");
    if !on.is_empty() {
        let l = list(&mut on.into_iter());
        crate::value::warn(format!("clip:{clip}: nothing says which nodes were on before its grade went off; switched on: {l}"))
    } else if !known && g.nodes.iter().any(|n| !n.enabled) {
        let l = list(&mut g.nodes.iter().filter(|n| !n.enabled).map(|n| n.id));
        crate::value::warn(format!("clip:{clip}: its grade is on; off by themselves and left so: {l} (grade_node op=set, values: {{enabled: true}})"))
    }
}
/// Slope/offset/power map onto gain, offset and gamma of a node (slope = gain, power = 1/gamma, lift 0).
pub(super) fn node_cdl(n: &Node) -> pc::cdl::Cdl {
    let d = pn_interchange::cdl::of_node(n);
    pc::cdl::Cdl { slope: d.slope, offset: d.offset, power: d.power, sat: d.sat }
}
fn set_cdl(p: &mut Project, sid: Id, clip: Id, c: &pc::cdl::Cdl) -> Result<()> {
    ed::mutate_grade(p, sid, clip, |g| {
        let n = g.nodes.iter_mut().find(|n| n.kind == NodeType::Corrector).context("no corrector")?;
        let s = schemas::node();
        // what the wheels cannot hold is said
        for (id, v) in pn_interchange::cdl::wheels(&pn_interchange::cdl::Cdl { slope: c.slope, offset: c.offset, power: c.power, sat: c.sat }) {
            crate::value::put(&mut n.params, s, id, v, None)?
        }
        n.params.reset("offset");
        Ok(())
    })
}
/// Own values of a node back to their defaults; its place, label, wires and windows stay (GT-1).
/// `photo`: it is of a photo, where a range of colour or light is a mask as a window is: what it does goes back, not where it works.
fn reset_node(g: &mut Grade, n: Id, photo: bool) -> Result<()> {
    let x = crate::there::node(g, n)?;
    let mut range = pn_model::ParamSet::default();
    let mut picked = vec![];
    if photo && super::photo::parts::is_mask(x) {
        picked = std::mem::take(&mut x.strokes);
        schemas::node().defs.iter().filter(|d| d.group == "qualifier" && !x.params.is_default(d.id)).for_each(|d| range.take(d.id, &x.params))
    }
    *x = Node {
        id: x.id,
        kind: x.kind,
        label: std::mem::take(&mut x.label),
        enabled: x.enabled,
        held: x.held,
        pos: x.pos,
        inputs: std::mem::take(&mut x.inputs),
        key_in: x.key_in,
        windows: std::mem::take(&mut x.windows),
        fx: std::mem::take(&mut x.fx),
        // (a shared one is reset in all its clips)
        shared: std::mem::take(&mut x.shared),
        shared_at: x.shared_at,
        locked: x.locked,
        params: range,
        strokes: picked,
        ..Default::default()
    };
    if x.kind == NodeType::Fx {
        schemas::begin(&x.fx, &mut x.params)
    }
    Ok(())
}
fn finite(v: &Value, what: &str) -> Result<f32> {
    let f = v.as_f64().with_context(|| format!("{what}: expected a number"))? as f32;
    ensure!(f.is_finite() && f.abs() < 1e7, "{what}: {v} is out of range");
    Ok(f)
}
fn pair(v: &Value, what: &str) -> Result<[f32; 2]> {
    ensure!(v.as_array().is_some_and(|l| l.len() == 2), "{what}: expected [x, y]");
    Ok([finite(&v[0], what)?, finite(&v[1], what)?])
}
fn curve_kinds(a: &Args) -> Result<Vec<CurveKind>> {
    let k = a.need("curve")?;
    if k == "rgb" {
        return Ok(vec![CurveKind::R, CurveKind::G, CurveKind::B]);
    }
    Ok(vec![serde_json::from_value(json!(k)).with_context(|| format!("unknown curve '{k}'"))?])
}
fn curve_points(a: &Args) -> Result<Curve> {
    let mut pts: Curve = a.list("points").iter().map(|p| pair(p, "points")).collect::<Result<_>>()?;
    for q in &pts {
        ensure!((-0.5..=1.5).contains(&q[0]) && (-1.0..=2.0).contains(&q[1]), "curve points must be around 0..1")
    }
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
    pts.dedup_by(|b, a| (b[0] - a[0]).abs() < 1e-4);
    Ok(pts)
}
/// Owner of a graph named by an argument: clip, "timeline:3", "group:5".
fn owner_arg(app: &App, a: &Args, seq: &Sequence) -> Result<Id> {
    let p = app.project();
    if let Some(s) = a.str("clip") {
        if let Some(id) = s.strip_prefix("timeline:").and_then(parse_id) {
            ensure!(p.sequences.contains_key(&id), "no timeline:{id}");
            return Ok(id);
        }
        if let Some(id) = s.strip_prefix("group:").and_then(parse_id) {
            ensure!(p.groups.iter().any(|g| g.id == id), "no group:{id}");
            return Ok(id);
        }
    }
    a.clip("clip", app, seq)
}
/// A node that is not there: which ones are.
fn known_node(p: &Project, sid: Id, owner: Id, n: Id) -> Result<()> {
    let own = p.seq(sid).and_then(|s| s.clip(owner)).map(|c| c.grade.iter().collect::<Vec<_>>());
    let line = || p.seq(owner).map(|s| s.grade.iter().collect::<Vec<_>>());
    let group = || p.groups.iter().find(|g| g.id == owner).map(|g| g.pre.iter().chain(&g.post).collect::<Vec<_>>());
    let nodes: Vec<Id> = own.or_else(line).or_else(group).unwrap_or_default().into_iter().flat_map(|g| g.nodes.iter().map(|n| n.id)).collect();
    ensure!(nodes.contains(&n), "there is no node {n} in it; nodes: {}", nodes.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", "));
    Ok(())
}
/// The graph of an owner that nodes are of; a group has two, and what is said has to tell which.
fn graph_meant(p: &Project, owner: Id, said: &[Id]) -> Result<ed::GraphOf> {
    let Some(g) = p.groups.iter().find(|g| g.id == owner) else { return Ok(said.first().copied().unwrap_or(0).into()) };
    let holds = |g: &Option<std::sync::Arc<Grade>>, n: Id| g.as_ref().is_some_and(|g| g.node(n).is_some());
    let Some(first) = said.first() else {
        return match (&g.pre, &g.post) {
            (Some(b), Some(x)) => {
                let one = |g: &Grade| g.nodes.first().map_or(String::new(), |n| format!(" (node:{owner}/{})", n.id));
                bail!("group:{owner} '{}' has a graph before its clips{} and one after{}: name a node of the one that is meant; nothing was done", g.name, one(b), one(x))
            }
            (None, Some(_)) => Ok(ed::GraphOf::After),
            _ => Ok(0.into()),
        };
    };
    for n in said {
        ensure!(holds(&g.pre, *n) || holds(&g.post, *n), "there is no node {n} in group:{owner}; nodes: {}", g.graphs().flat_map(|g| &g.nodes).map(|n| n.id.to_string()).collect::<Vec<_>>().join(", "));
    }
    let after = holds(&g.post, *first);
    ensure!(said.iter().all(|n| holds(&g.post, *n) == after), "the nodes {} of group:{owner} are of its two graphs, the one before its clips and the one after: one at a time; nothing was done", said.iter().map(Id::to_string).collect::<Vec<_>>().join(", "));
    Ok(if after { ed::GraphOf::After } else { (*first).into() })
}
/// (owner, node) of `node` as an address, else of `clip` and `node`.
/// The time of a key in an owner of nodes, when `at` is said.
fn key_at(app: &App, a: &Args, seq: &Sequence, owner: Id) -> Result<Option<Time>> {
    let Some(at) = a.time("at", app, seq)? else { return Ok(None) };
    params::key_time(&app.project(), seq, &params::Target::Node(owner, 0), Some(at)).map(Some).with_context(|| format!("at: {} is in none of its clips", tc(seq, at)))
}
/// Why a medium cannot be the matte of a node.
pub(super) fn no_matte(p: &Project, sid: Id, owner: Id, said: &str) -> Result<Id> {
    let id = said.trim().strip_prefix("media:").unwrap_or(said.trim()).parse::<Id>().ok().with_context(|| format!("'{said}' is no media item: matte \"media:7\""))?;
    ensure!(p.seq(sid).is_some_and(|s| s.clip(owner).is_some()), "a matte lies on the picture of a clip: nodes of a timeline and of groups have none");
    let m = p.media.get(&id).with_context(|| format!("media:{id} is not in this project"))?;
    ensure!(m.info.has_video(), "'{}' (media:{id}) has no picture", m.name);
    Ok(id)
}
/// The external matte of a node, as `grade_node` says it.
fn set_matte(p: &mut Project, a: &Args, sid: Id, owner: Id, n: Id, new: bool) -> Result<()> {
    let media = a.str("media").filter(|m| !m.is_empty());
    ensure!(p.seq(sid).is_some_and(|s| s.clip(owner).is_some()), "a matte lies on the picture of a clip: nodes of a timeline and of groups have none");
    // without one it is what is attached to the recording, the first or the one that is numbered (matte:2)
    let attached = |k: usize| -> Option<pn_model::mattes::Attached> { p.media.get(&p.seq(sid)?.clip(owner)?.media)?.attached(k).cloned() };
    let number = media.and_then(|m| m.strip_prefix("matte:")).map(|n| n.trim().parse::<usize>().ok().filter(|n| *n > 0).with_context(|| format!("media: 'matte:{n}' is no number of an attached matte"))).transpose()?;
    let chosen = match (media, number) {
        (_, Some(n)) => Some(attached(n).with_context(|| format!("the recording of clip:{owner} has no matte {n} attached: media_set values.mattes"))?),
        (None, None) if new => attached(1),
        _ => None,
    };
    ensure!(media.is_some() || chosen.is_some() || !new, "kind=matte needs media: the picture or clip of the pool that is the key (or media_set values.mattes attaches one to the recording)");
    let id = match &chosen {
        Some(a) => Some(no_matte(p, sid, owner, &format!("media:{}", a.media))?),
        None => media.map(|m| no_matte(p, sid, owner, m)).transpose()?,
    };
    let channel = a.get("channel").cloned().or(chosen.as_ref().filter(|c| !c.channel.is_empty()).map(|c| json!(c.channel)));
    let name = id.and_then(|i| p.media.get(&i)).map(|m| m.name.clone());
    ed::mutate_graph(p, sid, owner, n, |g| {
        let x = crate::there::node(g, n)?;
        ensure!(x.kind == NodeType::Corrector, "node {n} is no corrector: connect the key of a matte node to it");
        pn_model::mattes::set_matte(x, id);
        let s = schemas::node();
        if id.is_none() {
            ["matte_channel", "matte_offset"].iter().for_each(|k| x.params.reset(k));
            return Ok(());
        }
        for (k, v) in [("matte_channel", channel.as_ref()), ("matte_offset", a.get("offset")), ("key_invert", a.get("invert"))] {
            if let Some(v) = v.filter(|v| !v.is_null()) {
                x.params.set_json(s, k, v, None)?
            }
        }
        if let (true, true, Some(name)) = (new, x.label.is_empty(), name) {
            x.label = name
        }
        Ok(())
    })
}
/// The key of a node as the transparency of its clip.
fn alpha_out(app: &App, a: &Args, seq: &Sequence) -> Result<Out> {
    let (owner, node) = graph_args(app, a, seq)?;
    let on = a.bool("on").unwrap_or(true);
    let p = app.project();
    let c = seq.clip(owner).context("the transparency is that of a clip: a timeline and a group have none")?;
    let g = c.grade.as_ref().with_context(|| format!("clip:{owner} has no grade"))?;
    let keyed = |n: &Node| n.params.b(schemas::node(), schemas::np::QUAL_ON, Time::ZERO) || !n.windows.is_empty() || n.key_in != 0 || pn_model::mattes::matte(n).is_some();
    let gives = |n: &Node| n.params.b(schemas::node(), schemas::np::ALPHA_OUT, Time::ZERO);
    let last = || g.nodes.iter().rev().find(|n| n.kind == NodeType::Corrector && if on { keyed(n) } else { gives(n) }).map(|n| n.id);
    let id = match node {
        Some(n) => n,
        None => last().with_context(|| if on { format!("none of the nodes of clip:{owner} has a key: a qualifier, a window, a matte or a connected key") } else { format!("none of the nodes of clip:{owner} is its transparency") })?,
    };
    let n = g.node(id).with_context(|| format!("clip:{owner} has no node {id}"))?;
    ensure!(n.kind == NodeType::Corrector, "node {id} is no corrector: it has no key");
    if on && !keyed(n) {
        crate::value::warn(format!("node:{owner}/{id} has no key yet: all of the clip is there until it has one"))
    }
    drop(p);
    let ((), info) = app.mutate(a, "Key as transparency", |p| {
        ed::mutate_grade(p, seq.id, owner, |g| {
            let x = crate::there::node(g, id)?;
            if on { x.params.set_json(schemas::node(), "alpha_out", &json!(true), None) } else { x.params.reset("alpha_out"); Ok(()) }
        })
    })?;
    Ok(with(info, json!({"node": format!("node:{owner}/{id}"), "alpha_out": on})).into())
}
pub(super) fn graph_args(app: &App, a: &Args, seq: &Sequence) -> Result<(Id, Option<Id>)> {
    match a.str("node").filter(|n| n.starts_with("node:")) {
        Some(n) => match params::resolve(app, seq, n)? {
            params::Target::Node(c, n) => Ok((c, Some(n).filter(|n| *n != 0))),
            _ => bail!("'{n}' is not a node"),
        },
        None => {
            if let (Some(n), None, None) = (a.get("node").filter(|n| !n.is_null()), a.get("clip"), a.get("clips")) {
                bail!("node {n}: of which clip? Give the clip with it, or the address node:<clip>/<node>")
            }
            // (by its id or its place, as in an address; what has no grade yet has no node)
            let (owner, node) = (owner_arg(app, a, seq)?, a.opt_id("node")?);
            let named = |n: Id| match params::resolve(app, seq, &format!("node:{owner}/{n}")) {
                Ok(params::Target::Node(_, x)) if x != 0 => x,
                _ => n,
            };
            // (what is removed is named by its id: a number from before may be another's place by now)
            Ok((owner, node.map(|n| if a.op() == "remove" { n } else { named(n) })))
        }
    }
}
/// The node that `node` names by its address, as (owner, node); node 0 = the clip has no grade yet. None: it is a bare id, or nothing.
fn node_address(app: &App, seq: &Sequence, a: &Args) -> Result<Option<(Id, Id)>> {
    let Some(at) = a.str("node").filter(|n| n.starts_with("node:")) else { return Ok(None) };
    let params::Target::Node(owner, node) = params::resolve(app, seq, at)? else { bail!("'{at}' is not a node") };
    let mut clips = if a.get("clips").is_some() { a.clips("clips", app, seq)? } else { vec![] };
    if a.get("clip").is_some() {
        clips.push(a.clip("clip", app, seq)?)
    }
    if let Some(other) = clips.iter().find(|c| **c != owner) {
        bail!("{at} is not a node of clip:{other}: leave the clip out, or give the nodes as targets")
    }
    Ok(Some((owner, node)))
}
/// Addresses in `targets`, or the one in `node`, as (owner, node); node 0 = the clip has no grade yet.
pub(super) fn node_targets(app: &App, seq: &Sequence, a: &Args) -> Result<Vec<(Id, Id)>> {
    if a.get("targets").is_none() {
        let of = match node_address(app, seq, a)? {
            None if ["clip", "node"].iter().all(|k| a.get(k).is_some_and(|v| !v.is_null())) => match graph_args(app, a, seq)? {
                (owner, Some(n)) => Some((owner, n)),
                _ => None,
            },
            x => x,
        };
        return Ok(vec![of.context("give node addresses such as node:12/1")?]);
    }
    let v: Vec<(Id, Id)> = a
        .strings("targets")
        .iter()
        .map(|t| match params::resolve(app, seq, t)? {
            params::Target::Node(c, n) => Ok((c, n)),
            _ => bail!("'{t}' is not a node: use node:<clip>/<node>"),
        })
        .collect::<Result<_>>()?;
    ensure!(!v.is_empty(), "targets is empty: give node addresses such as node:12/1");
    Ok(v)
}
fn set_curves(app: &App, a: &Args, seq: &Sequence) -> Result<Out> {
    let t = node_targets(app, seq, a)?;
    let kinds = curve_kinds(a)?;
    let pts = curve_points(a)?;
    let (_, info) = app.mutate(a, "Curve", |p| {
        for (owner, n) in &t {
            let at = key_at(app, a, seq, *owner)?;
            ed::mutate_graph(p, seq.id, *owner, *n, |g| {
                let nid = if *n == 0 { g.output } else { *n };
                let x = crate::there::node(g, nid)?;
                super::shape_keys::change_curves(x, at, &|c| kinds.iter().for_each(|k| *c.get_mut(*k) = pts.clone()))
            })?
        }
        Ok(())
    })?;
    Ok(info.into())
}
/// Timeline, clip or group that holds a window, and its node.
pub(crate) fn find_window(p: &Project, seq: &Sequence, w: Id) -> Result<(Id, Id)> {
    let find = |owner: Id, g: &Grade| g.nodes.iter().find(|n| n.windows.iter().any(|x| x.id == w)).map(|n| (owner, n.id));
    seq.tracks()
        .flat_map(|t| t.clips.iter())
        .filter_map(|c| c.grade.as_ref().map(|g| (c.id, g)))
        .chain(seq.grade.iter().map(|g| (seq.id, g)))
        .chain(p.groups.iter().flat_map(|x| x.pre.iter().chain(&x.post).map(move |g| (x.id, g))))
        .find_map(|(id, g)| find(id, g))
        .with_context(|| format!("no window:{w}"))
}
/// What a new window of a kind looks like when nothing else is asked for.
/// The points that a new window begins with.
pub fn window_points(k: WindowType) -> Vec<[f32; 2]> {
    match k {
        WindowType::Polygon => vec![[0.36, 0.32], [0.64, 0.32], [0.68, 0.5], [0.64, 0.68], [0.36, 0.68], [0.32, 0.5]],
        WindowType::Bezier => {
            // an ellipse: four vertices with their handles
            let (rx, ry, k) = (0.16f32, 0.2f32, 0.5523f32);
            [(0.0, -1.0, 1.0, 0.0), (1.0, 0.0, 0.0, 1.0), (0.0, 1.0, -1.0, 0.0), (-1.0, 0.0, 0.0, -1.0)]
                .iter()
                .flat_map(|(x, y, dx, dy)| {
                    let at = |s: f32| [0.5 + (x + s * k * dx) * rx, 0.5 + (y + s * k * dy) * ry];
                    [at(-1.0), at(0.0), at(1.0)]
                })
                .collect()
        }
        _ => vec![],
    }
}
/// The graph of a clip, of a timeline or of a group.
fn graph_in(p: &Project, seq: Id, owner: Id, of: ed::GraphOf) -> Option<std::sync::Arc<Grade>> {
    if let Some(c) = p.seq(seq).and_then(|s| s.clip(owner)) {
        return c.grade.clone();
    }
    if let Some(s) = p.seq(owner) {
        return s.grade.clone();
    }
    p.groups.iter().find(|g| g.id == owner).and_then(|g| if of == ed::GraphOf::After { g.post.clone() } else { g.pre.clone() })
}
/// A connection as it is told: what is read (0 = the source), who reads it (0 = the output), at which input, or as its key.
fn wire_json(w: &ed::Wire) -> Value {
    match w {
        ed::Wire { from, to: 0, .. } => json!({"from": from, "to": 0}),
        ed::Wire { from, to, key: true, .. } => json!({"from": from, "to": to, "key": true}),
        ed::Wire { from, to, input, .. } => json!({"from": from, "to": to, "input": input}),
    }
}
fn node(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    let op = a.op();
    if op.starts_with("window_") && op != "window_add" {
        return window(app, a, &seq);
    }
    if matches!(op, "share" | "unlink" | "lock" | "rename" | "uses") {
        return shared_nodes::run(app, a);
    }
    if op.starts_with("preset") {
        return node_presets::run(app, a);
    }
    if op == "copy_to" {
        return copy_to(app, a, &seq);
    }
    if op == "swap_channels" {
        return swap_channels(app, a, &seq);
    }
    if op == "alpha_out" {
        return alpha_out(app, a, &seq);
    }
    if op == "copy" && a.get("windows").is_some() {
        let p = app.project();
        let v: Vec<Window> = a
            .list("windows")
            .iter()
            .map(|w| {
                let w = w.as_str().and_then(parse_id).context("windows: not a window id")?;
                let (owner, n) = find_window(&p, &seq, w)?;
                let mut x = ed_node(&p, &seq, owner, n).and_then(|n| n.windows.into_iter().find(|x| x.id == w)).context("no such window")?;
                // (its keyframes and its track counted from the head of what it is of)
                x.params.map_key_times(|t| t - Time(origin_of(&seq, owner)));
                Ok(x)
            })
            .collect::<Result<_>>()?;
        ensure!(!v.is_empty(), "windows is empty");
        let by: std::collections::BTreeSet<String> = a.list("windows").iter().filter_map(|w| w.as_str().and_then(parse_id)).filter_map(|w| find_window(&p, &seq, w).ok()).flat_map(|w| colour_makers(&p, &seq, w.0)).collect();
        // (as other copies are: with the minor of the project, by which a paste knows what 0.4.x copied. Windows have no expressions, in 0.4.x either:
        // `links::linkable`)
        app.set_clipboard(pn_model::twin::file(|| json!({"pounce": "windows", "by": by, "minor": pn_model::FORMAT_MINOR, "frame": [seq.width, seq.height], "from_head": true, "windows": v})));
        return Ok(json!({"copied": v.len()}).into());
    }
    let (owner, nid) = graph_args(app, a, &seq)?;
    let need = || nid.context("node is required");
    let picked = || -> Result<Vec<Id>> {
        let v: Vec<Id> = if a.get("nodes").is_some() { a.list("nodes").iter().filter_map(node_id).collect() } else { nid.into_iter().collect() };
        ensure!(!v.is_empty(), "nodes is empty");
        Ok(v)
    };
    // the graph that is meant, of a group the one that holds the nodes that are named; inside of a compound node or a layer where graph says it
    let inner = a.get("graph").map(|v| node_id(v).with_context(|| format!("graph: a compound node or a layer, by its id, not {v}"))).transpose()?;
    let said: Vec<Id> = {
        let of = |k: &str| a.get(k).and_then(node_id);
        let many = a.list("nodes").iter().filter_map(node_id).chain(a.get("positions").and_then(|v| v.as_object()).into_iter().flatten().filter_map(|(k, _)| parse_id(k))).collect::<Vec<_>>();
        let v = [of("after"), of("before"), nid, of("to"), of("from"), inner].into_iter().flatten().chain(many).filter(|n| *n != 0).collect();
        if op == "copy_to" { vec![] } else { v }
    };
    let which = |p: &Project| -> Result<ed::GraphOf> {
        let of = graph_meant(p, owner, &said)?;
        Ok(match inner {
            Some(c) if op != "layer" => {
                let g = graph_in(p, sid, owner, of);
                ensure!(c == 0 || g.as_ref().is_some_and(|g| g.node(c).is_some_and(|n| n.kind == NodeType::Compound)), "graph: there is no compound node or layer {c} in it");
                ed::GraphOf::In(c)
            }
            _ => of,
        })
    };
    let graph = |p: &Project| -> Result<Option<std::sync::Arc<Grade>>> { Ok(graph_in(p, sid, owner, which(p)?)) };
    let chosen = |p: &Project, ids: &[Id]| -> Result<Vec<Node>> {
        let g = graph(p)?.context("there is no grade yet")?;
        // (a compound node with what stands inside it)
        let ids = &ed::compound::with_insides(&g, ids)?;
        // in processing order, so that pasting keeps it
        let order = ed::topo_order(&g).context("the grade has a cycle")?;
        let v: Vec<Node> = order.iter().filter(|i| ids.contains(i)).filter_map(|i| g.node(*i).cloned()).collect();
        if let Some(n) = ids.iter().find(|i| g.node(**i).is_none()) {
            return Err(crate::there::no_node(&g, *n));
        }
        ensure!(v.len() == ids.len(), "the same node is named twice");
        Ok(v)
    };
    if op == "copy" {
        let v = chosen(&app.project(), &picked()?)?;
        let p = app.project();
        let nodes = apart(&p).nodes(&v, None).write(|| serde_json::to_value(&v))?;
        app.set_clipboard(json!({"pounce": "nodes", "by": colour_makers(&p, &seq, owner), "minor": pn_model::FORMAT_MINOR, "frame": [seq.width, seq.height], "origin": origin_of(&seq, owner), "nodes": nodes}));
        return Ok(json!({"copied": v.len()}).into());
    }
    let place = || -> Result<Option<[f32; 2]>> { a.get("pos").map(|v| pair(v, "pos")).transpose() };
    let positions = || -> Result<Vec<(Id, [f32; 2])>> {
        a.get("positions").and_then(|v| v.as_object()).into_iter().flatten().map(|(k, v)| Ok((parse_id(k).with_context(|| format!("positions: '{k}' is not a node id"))?, pair(v, "positions")?))).collect()
    };
    // what is connected, before and after: nothing goes without a word
    let joins = matches!(op, "add" | "remove" | "connect" | "disconnect" | "insert" | "extract" | "swap" | "paste" | "duplicate");
    let (r, info) = app.mutate(a, &format!("Node {}", op.replace('_', " ")), |p| {
        let of = if joins { Some(which(p)?) } else { None };
        let before = of.and_then(|of| graph_in(p, sid, owner, of));
        let mut r = match op {
            "add" => {
                let matte = a.str("kind") == Some("matte");
                ensure!(matte || a.get("media").is_none(), "media is of kind=matte");
                let k: NodeType = serde_json::from_value(json!(a.str("kind").filter(|_| !matte).unwrap_or("corrector")))?;
                let of = which(p)?;
                if graph(p)?.is_none() {
                    ed::mutate_graph(p, sid, owner, of, |_| Ok(()))?;
                }
                let after = match a.get("after").map(node_id) {
                    Some(x) => x.context("after must be a node id")?,
                    // (a matte reads nothing: it stands beside the others)
                    None if matte => 0,
                    None => graph(p)?.map(|g| ed::compound::output_of(&g, inner.unwrap_or(0))).unwrap_or(0),
                };
                let con = a.str("connect").unwrap_or(if matte { "free" } else { "serial" });
                if con == "outside" {
                    ensure!(k == NodeType::Corrector && a.get("fx").is_none(), "connect=outside is of a corrector");
                    let key = graph(p)?.and_then(|g| g.node(after).cloned());
                    let x = key.with_context(|| if after == 0 { "connect=outside is for what the key of a node leaves out: after names that node".to_string() } else { format!("no node {after}") })?;
                    ensure!(matches!(x.kind, NodeType::Corrector | NodeType::Fx), "node {after} has no key: connect=outside goes behind a corrector");
                }
                // in front of a node: between it and what it reads
                let before = a.get("before").map(|v| node_id(v).filter(|i| *i != 0).context("before must be a node id")).transpose()?;
                ensure!(before.is_none() || a.get("after").is_none() && con == "serial", "before puts a serial node in front of a node; without after and connect");
                // an effect, or a preset of one
                let preset = a.str("fx").and_then(|f| pn_engine::library::shelf().own(&if f.contains(':') { f.to_string() } else { format!("fx:{f}") }).cloned());
                if let Some(o) = &preset {
                    super::library::used(o);
                    ensure!(o.kind == "fx" && o.parts.is_empty(), "'{}' is {}: a node has one effect of the picture", o.name, if o.kind == "fx" { "a stack with outlines of its own" } else { "no effect of the picture" });
                }
                let fx = preset.as_ref().map(|o| o.base.as_str()).or(a.str("fx"));
                if let Some(fx) = fx {
                    params::fx_schema(fx)?;
                }
                let at = place()?;
                let n = if let Some(b) = before {
                    let x = graph(p)?.and_then(|g| g.node(b).cloned()).with_context(|| format!("no node {b}"))?;
                    ensure!(!matches!(x.kind, NodeType::Parallel | NodeType::Layer | NodeType::Combiner), "a node with several inputs has no one place in front of it; use insert with its input");
                    let up = x.inputs.first().copied().unwrap_or(0);
                    let n = ed::add_free_node(p, sid, owner, of, k, up, [x.pos[0], x.pos[1]])?;
                    // it stands where that one stood, which goes on with what follows
                    ed::mutate_graph(p, sid, owner, n, |g| {
                        g.nodes.iter_mut().filter(|m| m.id != n && m.pos[0] >= x.pos[0]).for_each(|m| m.pos[0] += 160.0);
                        Ok(())
                    })?;
                    ed::insert_node(p, sid, owner, n, up, b, 0)?;
                    n
                } else if con == "free" {
                    ed::add_free_node(p, sid, owner, of, k, after, at.unwrap_or_default())?
                } else {
                    ed::add_node_in(p, sid, owner, of, k, after, con == "parallel", con == "layer")?
                };
                if con == "outside" {
                    ed::connect_node(p, sid, owner, after, n, 0, true)?;
                    ed::mutate_graph(p, sid, owner, n, |g| crate::there::node(g, n)?.params.set_json(schemas::node(), "key_invert", &json!(true), None))?
                }
                if matte {
                    set_matte(p, a, sid, owner, n, true)?
                }
                ed::mutate_graph(p, sid, owner, n, |g| {
                    let x = g.node_mut(n).context("node")?;
                    if let Some(l) = a.str("label") {
                        x.label = l.into()
                    }
                    if let Some(fx) = fx {
                        x.kind = NodeType::Fx;
                        x.fx = fx.into();
                        if preset.is_none() {
                            schemas::begin(fx, &mut x.params)
                        }
                    }
                    if let Some(o) = &preset {
                        let s = x.schema();
                        o.values.iter().try_for_each(|(k, v)| value::set(&mut x.params, s, k, v, None, None))?
                    }
                    if let Some(at) = at {
                        x.pos = at
                    }
                    Ok(())
                })?;
                json!({"node": n, "address": format!("node:{owner}/{n}")})
            }
            "matte" => {
                which(p)?;
                let n = need()?;
                known_node(p, sid, owner, n)?;
                set_matte(p, a, sid, owner, n, false)?;
                json!({"node": n, "address": format!("node:{owner}/{n}")})
            }
            "remove" => {
                which(p)?;
                for n in picked()? {
                    known_node(p, sid, owner, n)?;
                    ed::remove_node(p, sid, owner, n)?
                }
                Value::Null
            }
            "connect" => {
                let from = a.get("from").and_then(node_id).unwrap_or(0);
                let to = a.get("to").and_then(node_id).context("to is required")?;
                let of = which(p)?;
                ed::connect_node_in(p, sid, owner, of, from, to, a.u32("input").unwrap_or(0) as usize, a.bool("key").unwrap_or(false))?;
                Value::Null
            }
            "disconnect" => {
                let to = a.get("to").and_then(node_id).context("to is required")?;
                let of = which(p)?;
                ed::disconnect_node_in(p, sid, owner, of, to, a.u32("input").unwrap_or(0) as usize, a.bool("key").unwrap_or(false))?;
                Value::Null
            }
            "extract" => {
                let v = picked()?;
                which(p)?;
                for n in &v {
                    known_node(p, sid, owner, *n)?
                }
                ed::extract_nodes(p, sid, owner, &v)?;
                json!({"free": v})
            }
            "swap" => {
                let v = picked()?;
                which(p)?;
                for n in &v {
                    known_node(p, sid, owner, *n)?
                }
                ensure!(v.len() == 2, "swap takes two nodes: nodes: [2, 5]");
                ed::swap_nodes(p, sid, owner, v[0], v[1])?;
                Value::Null
            }
            "insert" => {
                let said = |k: &str| a.get(k).map(|v| node_id(v).with_context(|| format!("{k} must be a node id"))).transpose();
                which(p)?;
                let w = ed::insert_on(p, sid, owner, need()?, ed::On { from: said("from")?, to: said("to")?, input: a.u32("input").map(|i| i as usize) })?;
                json!({"wire": wire_json(&w)})
            }
            "move" => {
                let v = positions()?;
                ensure!(!v.is_empty(), "positions is empty");
                let of = which(p)?;
                ed::mutate_graph(p, sid, owner, of, |g| {
                    for (n, at) in &v {
                        crate::there::node(g, *n)?.pos = *at
                    }
                    Ok(())
                })?;
                Value::Null
            }
            "duplicate" => {
                let ids = picked()?;
                let v = chosen(p, &ids)?;
                let at = positions()?;
                let pos: Vec<[f32; 2]> = v.iter().map(|n| at.iter().find(|x| x.0 == n.id).map_or([n.pos[0] + 24.0, n.pos[1] + 24.0], |x| x.1)).collect();
                // a copy at a given place stays free; otherwise it goes right after the node it was made from
                let after = at.is_empty().then(|| v.last().map(|n| n.id)).flatten();
                let of = which(p)?;
                let new = ed::paste_nodes_in(p, sid, owner, of, &v, if at.is_empty() { &[] } else { &pos }, after)?;
                json!({"nodes": new})
            }
            "paste" if a.get("still").is_none() && a.get("path").is_none() && app.clipboard()["pounce"] == "windows" => {
                let v: Vec<Window> = serde_json::from_value(app.clipboard()["windows"].clone()).context("the clipboard does not hold windows")?;
                crate::value::pasted(&app.clipboard());
                // what is tracked or keyed keeps its distance from the head
                let by = if app.clipboard()["from_head"] == true { Time(p.seq(sid).map_or(0, |s| origin_of(s, owner))) } else { Time::ZERO };
                let v = fitted(app, p, sid, vec![ed::node_later(&Node { windows: v, ..Default::default() }, by)]).remove(0).windows;
                let ids: Vec<Id> = v.iter().map(|_| p.new_id()).collect();
                let of = which(p)?;
                let n = ed::mutate_graph(p, sid, owner, of, |g| {
                    let n = nid.unwrap_or(g.output);
                    let x = crate::there::node(g, n)?;
                    ensure!(matches!(x.kind, NodeType::Corrector | NodeType::Fx), "only correctors and effects have windows");
                    x.windows.extend(v.iter().zip(&ids).map(|(w, id)| Window { id: *id, ..w.clone() }));
                    Ok(n)
                })?;
                json!({"windows": ids.iter().map(|i| format!("window:{i}")).collect::<Vec<_>>(), "node": n})
            }
            "paste" => {
                let v: Vec<Node> = if let Some(id) = a.opt_id("still")? {
                    let g = p.stills.iter().find(|s| s.id == id).with_context(|| format!("no still:{id}"))?.grade_for(frame_of(p, sid));
                    in_order(&ed::without_covers(&g))?
                } else if let Some(f) = a.str("path") {
                    let (_, g, spaces) = load_grade(&saved_path(f)?, p)?;
                    crate::spaces_came::with_grade(p, &g, &spaces);
                    in_order(&ed::without_covers(&g))?
                } else {
                    let c = app.clipboard();
                    ensure!(c["pounce"] == "nodes", "no nodes copied; use grade_node(op=copy) first");
                    let mut v: Vec<Node> = serde_json::from_value(c["nodes"].clone()).context("the clipboard does not hold nodes")?;
                    crate::value::pasted(&c);
                    of_04(v.iter_mut(), p);
                    // keyframes keep their distance from the head
                    let by = Time(p.seq(sid).map_or(0, |s| origin_of(s, owner))) - Time(c["origin"].as_i64().unwrap_or(0));
                    fitted(app, p, sid, v.iter().map(|n| ed::node_later(n, by)).collect())
                };
                // a clip without a grade gets these nodes and no empty one before them
                let of = which(p)?;
                let empty = graph(p)?.is_none();
                if empty {
                    ed::mutate_graph(p, sid, owner, of, |_| Ok(()))?;
                }
                let now = graph(p)?.map_or(0, |g| ed::compound::output_of(&g, inner.unwrap_or(0)));
                let blank = if empty { now } else { 0 };
                let after = match a.get("after").map(node_id) {
                    Some(x) if !empty => x.context("after must be a node id")?,
                    _ => nid.filter(|_| !empty).unwrap_or(now),
                };
                let new = ed::paste_nodes_in(p, sid, owner, of, &v, &[], Some(after))?;
                if blank != 0 {
                    ed::remove_node(p, sid, owner, blank)?;
                }
                json!({"nodes": new})
            }
            "set" => {
                let nid = need()?;
                let label = a.get("values").and_then(|v| v.get("label")).map(|v| v.as_str().map(str::to_string).with_context(|| format!("label: expected a text, not {v}"))).transpose()?;
                if let Some((l, n)) = label.as_ref().zip(ed_node(p, &seq, owner, nid)).filter(|x| !x.1.shared.is_empty()) {
                    ed::check_shared_name(p, &n.shared, l)?
                }
                ed::mutate_graph(p, sid, owner, nid, |g| {
                    let values = a.get("values").and_then(|v| v.as_object()).context("values is required")?;
                    if let Some(v) = values.get("enabled") {
                        let on = v.as_bool().with_context(|| format!("enabled: expected true or false, not {v}"))?;
                        ensure!(g.set_enabled(nid, on), "{}", crate::there::no_node(g, nid))
                    }
                    if let Some(v) = values.get("source") {
                        let on = v.as_bool().with_context(|| format!("source: expected true or false, not {v}"))?;
                        ed::compound::set_source(g, nid, on)?
                    }
                    let x = crate::there::node(g, nid)?;
                    for (k, v) in values {
                        match k.as_str() {
                            "label" => x.label = label.clone().unwrap_or_default(),
                            "label_color" => x.color = serde_json::from_value(v.clone()).with_context(|| format!("label_color: a label colour (schema_get has them), not {v}"))?,
                            "enabled" | "source" => (),
                            "lut" => x.lut = lut_id(v.as_str().with_context(|| format!("lut: expected a path or builtin:<id>, not {v}"))?)?,
                            "lut_mix" => x.lut_mix = between(finite(v, "lut_mix")? as f64, limits::MIX, "lut_mix", "")?,
                            "pos" => x.pos = pair(v, "pos")?,
                            "strokes" => {
                                let l: Vec<KeyStroke> = serde_json::from_value(v.clone()).context("strokes: [{sub?, colors: [[r, g, b], ...]}], colours as the qualifier sees them; [] takes all away")?;
                                ensure!(l.iter().flat_map(|s| s.colors.iter().flatten()).all(|c| c.is_finite() && (0.0..=1.0).contains(c)), "strokes: a colour is three numbers from 0 to 1");
                                x.strokes = l
                            }
                            _ => { let s = x.schema(); value::set(&mut x.params, s, k, &value::kept_of(s, k, v), None, None)? }
                        }
                    }
                    Ok(())
                })?;
                Value::Null
            }
            "compound" => {
                let v = picked()?;
                which(p)?;
                for n in &v {
                    known_node(p, sid, owner, *n)?
                }
                let m = ed::compound::make_compound(p, sid, owner, &v, a.str("label").unwrap_or(""))?;
                json!({"node": m.node, "address": format!("node:{owner}/{}", m.node), "nodes": v, "input": m.input, "output": m.output})
            }
            "decompose" => {
                let n = need()?;
                which(p)?;
                known_node(p, sid, owner, n)?;
                json!({"nodes": ed::compound::decompose(p, sid, owner, n)?})
            }
            "layer" => {
                let of = which(p)?;
                let index = a.u32("index").map(|i| i as usize);
                let r = match nid {
                    None => {
                        let (l, first) = ed::compound::add_layer(p, sid, owner, of, index)?;
                        json!({"node": l, "address": format!("node:{owner}/{l}"), "nodes": [first]})
                    }
                    Some(l) => {
                        known_node(p, sid, owner, l)?;
                        let i = index.context("index: the place that the layer goes to, 2 (right over the first graph) to 8")?;
                        ed::compound::move_layer(p, sid, owner, l, i)?;
                        json!({"node": l})
                    }
                };
                let layers = graph_in(p, sid, owner, of).map_or(vec![], |g| g.layers.clone());
                with(r, json!({"layers": layers}))
            }
            "window_add" => {
                let wid = p.new_id();
                let kind: WindowType = serde_json::from_value(json!(a.str("shape").unwrap_or("circle")))?;
                let of = which(p)?;
                let n = ed::mutate_graph(p, sid, owner, of, |g| {
                    let n = nid.unwrap_or(g.nodes.first().map(|n| n.id).unwrap_or(0));
                    let x = crate::there::node(g, n)?;
                    ensure!(matches!(x.kind, NodeType::Corrector | NodeType::Fx), "only correctors and effects have windows");
                    let mut w = Window { id: wid, kind, points: window_points(kind), ..Default::default() };
                    set_window(a, &mut w, None)?;
                    x.windows.push(w);
                    Ok(n)
                })?;
                json!({"window": format!("window:{wid}"), "node": n})
            }
            _ => {
                let nid = need()?;
                ed::mutate_graph(p, sid, owner, nid, |g| {
                    let x = crate::there::node(g, nid)?;
                    let order: Vec<usize> = a.list("values").iter().filter_map(|v| v.as_u64().map(|x| x as usize)).collect();
                    let old = x.inputs.clone();
                    let mut seen = order.clone();
                    seen.sort_unstable();
                    seen.dedup();
                    ensure!(
                        seen.len() == old.len() && order.len() == old.len() && order.iter().all(|i| *i < old.len()),
                        "values must be a permutation of input indices"
                    );
                    x.inputs = order.iter().map(|i| old[*i]).collect();
                    Ok(())
                })?;
                Value::Null
            }
        };
        if let (Some(b), Some(now)) = (before, of.and_then(|of| graph_in(p, sid, owner, of))) {
            let gone = if op == "remove" { picked()? } else { vec![] };
            let v: Vec<Value> = ed::cut(&b, &now, nid.as_slice()).iter().filter(|w| !gone.contains(&w.from) && !gone.contains(&w.to)).map(wire_json).collect();
            if !v.is_empty() {
                r = with(if r.is_null() { json!({}) } else { r }, json!({"disconnected": v}))
            }
        }
        Ok(r)
    })?;
    if op == "set" && a.get("values").is_some_and(|v| v.get("lut").is_some()) || op == "paste" {
        crate::look_space::say(app, sid, &[owner])
    }
    // a matte that ends before its clip, or begins later: there is none there
    if matches!(op, "add" | "matte" | "set") {
        let p = app.project();
        if let Some((s, c)) = p.seq(sid).and_then(|s| Some((s, s.clip(owner)?))) {
            for (node, matte, frames, first) in pn_model::mattes::beyond(&p, s.rate, c) {
                let name = p.media.get(&matte).map_or(String::new(), |m| m.name.clone());
                crate::value::warn(format!("node:{owner}/{node}: '{name}' has no picture for {frames} frames of {} from {}: the key is empty there", c.name, s.rate.timecode(s.rate.to_frame(first + s.start_tc), s.drop_frame)))
            }
        }
    }
    Ok(with(info, r).into())
}
/// Nodes that reach the output, every node after its inputs.
fn in_order(g: &Grade) -> Result<Vec<Node>> {
    let order = ed::topo_order(g).context("the grade has a cycle")?;
    let v: Vec<Node> = order.iter().filter_map(|i| g.node(*i).cloned()).collect();
    ensure!(!v.is_empty(), "it has no nodes");
    Ok(v)
}
/// Node ids may come as numbers, "3", "node:12/3"; 0 is the source or the output.
pub(super) fn node_id(v: &Value) -> Option<Id> {
    match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => {
            let s = s.rsplit('/').next().unwrap_or(s);
            if s.trim() == "0" { Some(0) } else { parse_id(s) }
        }
        _ => None,
    }
}
/// Outlines are their points; a centre, size or rotation would change nothing.
pub(super) fn outline_has_points_only(w: &Window, param: &str) -> Result<()> {
    let outline = matches!(w.kind, WindowType::Polygon | WindowType::Bezier);
    ensure!(!outline || !matches!(param, "center" | "size" | "rotation"), "a polygon or curve window is moved by its points (points) or its tracking (track_pos, track_scale, track_rotation), it has no {param}");
    Ok(())
}
fn set_window(a: &Args, w: &mut Window, t: Option<Time>) -> Result<()> {
    ensure!(t.is_none() || a.get("points").is_some(), "at is of points: values have keyframes of their own (param_set with at, keyframe)");
    if let Some(v) = a.get("values").and_then(|v| v.as_object()) {
        for (k, v) in v {
            outline_has_points_only(w, k)?;
            value::set(&mut w.params, schemas::window(), k, v, None, None)?
        }
    }
    if a.get("points").is_some() {
        let points: Vec<[f32; 2]> = a.list("points").iter().map(|p| pair(p, "points")).collect::<Result<_>>()?;
        ensure!(t.is_none() || matches!(w.kind, WindowType::Polygon | WindowType::Bezier), "window:{} has no points of its own: window_convert makes a curve of it", w.id);
        ensure!(t.is_none() || points.len() >= 3 && (w.kind == WindowType::Polygon || points.len() >= 6 && points.len().is_multiple_of(3)), "an outline has at least three corners, a curve two points with their handles");
        super::shape_keys::change_points(w, t, points)?
    }
    if let Some(i) = a.bool("invert") {
        w.invert = i
    }
    if let Some(e) = a.bool("enabled") {
        w.disabled = !e
    }
    if let Some(n) = a.str("name") {
        w.name = n.into()
    }
    if let Some(c) = a.str("combine") {
        w.op = serde_json::from_value(json!(c))?
    }
    ensure!(!(w.kind == WindowType::Polygon && w.points.len() < 3), "polygon windows need at least 3 points");
    ensure!(!(w.kind == WindowType::Bezier && (w.points.len() < 6 || !w.points.len().is_multiple_of(3))), "curve windows need at least 2 points with two handles each (in, point, out)");
    Ok(())
}
/// A window as a curve with the same outline at `t`, and the same edge. Its track moves both alike; keyframes of what a curve has not are told.
fn to_curve(w: &mut Window, t: Time, aspect: f32) -> Result<Vec<&'static str>> {
    let s = schemas::window();
    if w.kind == WindowType::Polygon && !w.shapes.is_empty() {
        // (a curve has the outline of one moment)
        let now = w.points_at(t).into_owned();
        super::shape_keys::change_points(w, None, now)?
    }
    let (c, size) = (w.params.value(s, "center", t), w.params.value(s, "size", t));
    let (sin, cos) = w.params.float(s, "rotation", t).to_radians().sin_cos();
    // in heights of the picture, about the centre
    let (rx, ry) = (size[0] * aspect, size[1]);
    let place = |p: [f32; 2]| [c[0] + (p[0] * cos - p[1] * sin) / aspect, c[1] + p[0] * sin + p[1] * cos];
    let soft: Box<dyn Fn([f32; 4]) -> [f32; 4]>;
    // corners with straight sides: the arms lie on them
    let straight = |v: &[[f32; 2]]| -> Vec<[f32; 2]> {
        let n = v.len();
        let third = |a: [f32; 2], b: [f32; 2]| [a[0] + (b[0] - a[0]) / 3.0, a[1] + (b[1] - a[1]) / 3.0];
        (0..n).flat_map(|i| [third(v[i], v[(i + n - 1) % n]), v[i], third(v[i], v[(i + 1) % n])]).collect()
    };
    match w.kind {
        WindowType::Circle => {
            // four arcs of a quarter: a cubic is 0.03 % of the radius off
            const K: f32 = 0.552_284_8;
            let at = |x: f32, y: f32| place([x * rx, y * ry]);
            w.points = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)].iter().flat_map(|&(x, y)| [at(x + y * K, y - x * K), at(x, y), at(x - y * K, y + x * K)]).collect();
            // (an ellipse has a softer edge where it is wider: the mean of it)
            let r = (rx * ry).max(0.0).sqrt();
            soft = Box::new(move |v| v.map(|x| x * r));
        }
        WindowType::Linear => {
            w.points = straight(&[[-rx, -ry], [rx, -ry], [rx, ry], [-rx, ry]].map(place));
            // each side has its own, on both sides of it: the mean of them
            soft = Box::new(move |v| [(v[0] * rx + v[1] * rx + v[2] * ry + v[3] * ry) / 4.0; 4]);
        }
        WindowType::Polygon => {
            w.points = straight(&w.points.clone());
            soft = Box::new(|v| v);
        }
        WindowType::Bezier => bail!("window:{} is a curve", w.id),
        WindowType::Gradient => bail!("window:{} is a gradient: it has no outline", w.id),
        _ => bail!("window:{} is a mask: it has no outline of points", w.id),
    }
    let mut gone = vec![];
    if w.kind != WindowType::Polygon {
        w.params.map_values(s, "softness", t, &|_, v| soft(v));
        for id in ["center", "size", "rotation"] {
            if w.params.animated(id) {
                gone.push(id)
            }
            w.params.reset(id)
        }
    }
    w.kind = WindowType::Bezier;
    Ok(gone)
}
fn window(app: &App, a: &Args, seq: &Sequence) -> Result<Out> {
    let w = a.id("window")?;
    let (owner, nid) = find_window(&app.project(), seq, w)?;
    // (the window names its clip; another one beside it is a mistake)
    if let Some(c) = a.get("clip").and_then(Value::as_str).and_then(parse_id).filter(|c| *c != owner) {
        bail!("window:{w} is not in clip:{c}, its node is node:{owner}/{nid}; nothing was done")
    }
    // a curve has the outline of one moment
    let at = match a.op() {
        "window_convert" => a.time("at", app, seq)?.map_or_else(|| Ok(app.playhead(seq)), |t| crate::there::inside(seq, t))?,
        _ => Time::ZERO,
    };
    let at_key = if a.op() == "window_set" { key_at(app, a, seq, owner)? } else { None };
    let (r, info) = app.mutate(a, &format!("Window {}", a.op().trim_start_matches("window_")), |p| {
        let copy = p.new_id();
        ed::mutate_graph(p, seq.id, owner, nid, |g| {
            let to = match a.op() {
                "window_duplicate" if a.get("node").is_some() => a.get("node").and_then(node_id).context("node must be a node id")?,
                _ => nid,
            };
            let x = crate::there::node(g, nid)?;
            let i = x.windows.iter().position(|x| x.id == w).context("no such window")?;
            Ok(match a.op() {
                "window_remove" => {
                    x.windows.remove(i);
                    Value::Null
                }
                "window_duplicate" => {
                    let mut n = x.windows[i].clone();
                    n.id = copy;
                    let s = schemas::window();
                    let c = n.params.value(s, "center", Time::ZERO);
                    if !n.params.animated("center") && !matches!(n.kind, WindowType::Polygon | WindowType::Bezier) {
                        n.params.set(s, "center", [c[0] + 0.02, c[1] + 0.02, 0.0, 0.0], None)?
                    }
                    n.points.iter_mut().for_each(|q| *q = [q[0] + 0.02, q[1] + 0.02]);
                    let y = crate::there::node(g, to)?;
                    let at = if to == nid { i + 1 } else { y.windows.len() };
                    y.windows.insert(at, n);
                    json!({"window": format!("window:{copy}")})
                }
                "window_convert" => {
                    let t = seq.clip(owner).map_or(at, |c| c.local_time(at));
                    let gone = to_curve(&mut x.windows[i], t, seq.width as f32 / seq.height.max(1) as f32)?;
                    if !gone.is_empty() {
                        value::warn(format!("window:{w}: a curve has no {}: what moved them is gone, the outline is the one of {}", gone.join(", "), tc(seq, at)))
                    }
                    Value::Null
                }
                _ => {
                    set_window(a, &mut x.windows[i], at_key)?;
                    if let Some(k) = a.i64("index") {
                        let y = x.windows.remove(i);
                        let k = crate::reasons::place("index", k, x.windows.len())?;
                        x.windows.insert(k, y)
                    }
                    Value::Null
                }
            })
        })
    })?;
    Ok(with(info, r).into())
}
/// What a node does to the picture, onto other nodes; their places, labels and wires stay.
/// Where the keyframes of what an object has count from: the head of a clip, else the beginning of the timeline.
pub(super) fn origin_of(seq: &Sequence, owner: Id) -> i64 {
    seq.clip(owner).map_or(0, |c| c.key_origin.0)
}
fn copy_to(app: &App, a: &Args, seq: &Sequence) -> Result<Out> {
    // (its keyframes counted from the head)
    let src = match a.str("from") {
        Some(f) => match params::resolve(app, seq, f)? {
            params::Target::Node(o, n) if n != 0 => {
                let x = ed_node(&app.project(), seq, o, n).with_context(|| format!("no such node: {f}"))?;
                ed::node_later(&x, Time(-origin_of(seq, o)))
            }
            _ => bail!("from must be the address of a node (node:12/3)"),
        },
        None => {
            let c = app.clipboard();
            ensure!(c["pounce"] == "nodes", "no nodes copied; use grade_node(op=copy) first, or give from");
            let mut x: Node = serde_json::from_value(c["nodes"][0].clone()).context("the clipboard does not hold a node")?;
            crate::value::pasted(&c);
            of_04([&mut x], &app.project());
            ed::node_later(&x, Time(-c["origin"].as_i64().unwrap_or(0)))
        }
    };
    let parts = copied_parts(a, &src)?;
    let t = node_targets(app, seq, a)?;
    let (_, info) = app.mutate(a, "Copy node", |p| {
        for (owner, n) in &t {
            let ids: Vec<Id> = src.windows.iter().map(|_| p.new_id()).collect();
            let origin = Time(origin_of(seq, *owner));
            let copy = |g: &mut Grade| {
                let nid = if *n == 0 { g.output } else { *n };
                ed::copy_to_node(crate::there::node(g, nid)?, &src, &parts, origin, &ids)
            };
            ed::as_copies(|| ed::mutate_graph(p, seq.id, *owner, *n, copy))?
        }
        Ok(())
    })?;
    Ok(info.into())
}
/// Two outputs of the RGB mixer exchange their rows. Black and white has one row, of the red output: nothing of the others is seen.
fn swap_channels(app: &App, a: &Args, seq: &Sequence) -> Result<Out> {
    let (x, y) = match a.need("channels")? {
        "rg" => ("mix_r", "mix_g"),
        "gb" => ("mix_g", "mix_b"),
        "rb" => ("mix_r", "mix_b"),
        c => bail!("channels: '{c}' is none of rg, gb, rb"),
    };
    let t = match a.get("targets") {
        Some(_) => node_targets(app, seq, a)?,
        None => {
            let (owner, n) = graph_args(app, a, seq)?;
            vec![(owner, n.context("node is required (or targets: node addresses)")?)]
        }
    };
    let (_, info) = app.mutate(a, "Swap channels", |p| {
        for (owner, n) in &t {
            ed::mutate_graph(p, seq.id, *owner, *n, |g| {
                let nid = if *n == 0 { g.output } else { *n };
                let n = crate::there::node(g, nid)?;
                ensure!(n.kind == NodeType::Corrector, "node {nid} has no RGB mixer: it is a {} node", json!(n.kind).as_str().unwrap_or("other"));
                let mono = schemas::node();
                ensure!(n.params.animated("mix_mono") || n.params.float(mono, "mix_mono", Time::ZERO) < 0.5, "node {nid} is in black and white, where only the red output counts: param_set mix_mono false first");
                n.params.exchange(mono, x, y)
            })?
        }
        Ok(())
    })?;
    Ok(info.into())
}
/// The agents who made the colour of what a graph is of (a clip, the timeline, a group): what is copied of it is theirs where it is pasted.
fn colour_makers(p: &Project, seq: &Sequence, owner: Id) -> Vec<String> {
    let ai = seq.clip(owner).map(|c| &c.by_ai).or_else(|| p.groups.iter().find(|g| g.id == owner).map(|g| &g.by_ai)).unwrap_or(&seq.by_ai);
    crate::makers::agents_of(ai, &["colour"])
}
/// What of a node is copied: `params` names parameters, groups of them, curves, lut or windows; nothing named is all of it.
fn copied_parts(a: &Args, src: &Node) -> Result<ed::NodeParts> {
    let keys = match a.str("keyframes") {
        Some("only") => ed::KeyGroups::Only,
        Some("without") => ed::KeyGroups::Without,
        _ => ed::KeyGroups::With,
    };
    if a.get("params").is_none() {
        // keyframes alone are of parameters
        let all = keys != ed::KeyGroups::Only;
        return Ok(ed::NodeParts { params: None, curves: all, lut: all, windows: all, keys });
    }
    Ok(ed::NodeParts { keys, ..node_parts(&a.strings("params"), src)? })
}
/// Parts of a node by their names.
pub(super) fn node_parts(names: &[String], src: &Node) -> Result<ed::NodeParts> {
    ensure!(!names.is_empty(), "params is empty");
    let s = src.schema();
    let mut out = ed::NodeParts { params: Some(vec![]), ..Default::default() };
    for n in names {
        match n.as_str() {
            "curves" => out.curves = true,
            "lut" => out.lut = true,
            "windows" => out.windows = true,
            n => {
                let found: Vec<String> = s.defs.iter().filter(|d| d.id == n || d.group == n).map(|d| d.id.to_string()).collect();
                if found.is_empty() {
                    let mut all: Vec<&str> = s.defs.iter().flat_map(|d| [d.group, d.id]).chain(["curves", "lut", "windows"]).collect();
                    all.sort();
                    all.dedup();
                    bail!("params: this node has no '{n}'. Similar: {}", crate::nearest(n, all.iter().copied()).join(", "))
                }
                out.params.get_or_insert_default().extend(found)
            }
        }
    }
    Ok(out)
}
pub(super) fn ed_node(p: &Project, seq: &Sequence, owner: Id, n: Id) -> Option<Node> {
    let groups = p.groups.iter().filter(|g| g.id == owner).flat_map(|g| g.pre.iter().chain(&g.post));
    let clip = seq.clip(owner).and_then(|c| c.grade.as_ref());
    let line = p.seq(owner).and_then(|s| s.grade.as_ref());
    clip.into_iter().chain(line).chain(groups).find_map(|g| g.node(n).cloned())
}

// ------------------------------------------------------------------ versions
/// `versions` holds every version in order; the one named like the grade in use is its place (its content is written when another is
/// chosen). Without versions the grade in use is the only one.
fn version_slots(c: &mut Clip) -> usize {
    // what is shared is none of its own
    if !c.shared.is_empty() {
        return c.versions.len();
    }
    let mut cur = c.grade.as_deref().cloned().unwrap_or_default();
    if c.versions.is_empty() {
        if cur.name.is_empty() {
            cur.name = "1".into();
        }
        c.grade = c.grade.is_some().then(|| std::sync::Arc::new(cur.clone()));
        c.versions.push(std::sync::Arc::new(cur));
        return 0;
    }
    match c.versions.iter().position(|v| sys::same_name(&v.name, &cur.name)) {
        Some(i) => {
            c.versions[i] = std::sync::Arc::new(cur);
            i
        }
        None => {
            // a grade that came from elsewhere takes the place of the last version in use: none is known, so it becomes a new one
            cur.name = free_name(c, &cur.name);
            if c.grade.is_some() {
                c.grade = Some(std::sync::Arc::new(cur.clone()));
            }
            c.versions.push(std::sync::Arc::new(cur));
            c.versions.len() - 1
        }
    }
}
fn free_name(c: &Clip, want: &str) -> String {
    ed::free_version(c, want)
}
/// One of its versions comes into use; what covers somebody in the clip stays.
fn take_version(c: &mut Clip, i: usize) {
    c.grade = Some(ed::with_covers_of(&c.versions[i], c))
}
/// A version of a clip: one of its own, or one that its source shares.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    /// "" = one that has no name.
    pub name: String,
    pub shared: bool,
    pub current: bool,
}
/// Every version of a clip: those of its own in their order, then those of its source.
pub fn versions_of(p: &Project, c: &Clip) -> Vec<Version> {
    let (cur, n) = version_state(c);
    let own = if c.shared.is_empty() { n } else { n - 1 };
    let name = |i: usize| c.grade.as_ref().filter(|_| i == cur).or(c.versions.get(i)).map(|g| g.name.clone()).unwrap_or_default();
    let mut out: Vec<Version> = (0..own).map(|i| Version { name: name(i), shared: false, current: i == cur }).collect();
    let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media);
    out.extend(m.iter().flat_map(|m| &m.grades).map(|g| Version { name: g.name.clone(), shared: true, current: g.name == c.shared }));
    out
}
/// How many there are.
pub fn version_count(p: &Project, c: &Clip) -> usize {
    let own = version_state(c).1 - !c.shared.is_empty() as usize;
    own + p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media).map_or(0, |m| m.grades.len())
}
/// The grade of one of those, as the clip has it when it is in use.
pub fn version_grade(p: &Project, c: &Clip, i: usize) -> Option<std::sync::Arc<Grade>> {
    let v = versions_of(p, c).into_iter().nth(i)?;
    if v.current {
        return c.grade.clone();
    }
    if !v.shared {
        return c.versions.get(i).map(|g| ed::with_covers_of(g, c));
    }
    let g = p.media.get(&c.media)?.grades.iter().find(|g| g.name == v.name)?.clone();
    let mut q = Project { next_id: p.next_id, ..Default::default() };
    Some(ed::for_clip(&mut q, &Clip { shared: g.name.clone(), ..c.clone() }, &g))
}
/// What `grade_version` calls it.
pub fn version_args(v: &[Version], i: usize) -> Value {
    match v.get(i) {
        Some(v) if v.shared => json!({"shared": v.name}),
        _ => json!({"index": i}),
    }
}
/// Index of the version in use and number of versions.
pub fn version_state(c: &Clip) -> (usize, usize) {
    let name = c.grade.as_ref().map_or("", |g| g.name.as_str());
    // a shared one stands behind those of its own
    if !c.shared.is_empty() {
        return (c.versions.len(), c.versions.len() + 1);
    }
    match c.versions.iter().position(|v| sys::same_name(&v.name, name)) {
        _ if c.versions.is_empty() => (0, 1),
        Some(i) => (i, c.versions.len()),
        None => (c.versions.len(), c.versions.len() + 1),
    }
}
/// The group whose versions are meant: `clip` or the only one of `clips` is the address of a group.
fn versions_of_group(app: &App, a: &Args) -> Result<Option<Id>> {
    let names = if a.get("clips").is_some() { a.strings("clips") } else { a.str("clip").map(str::to_string).into_iter().collect() };
    let Some(g) = names.iter().find(|n| n.starts_with("group:")) else { return Ok(None) };
    ensure!(names.len() == 1, "the versions of one group at a time: {g} and others were named");
    let id = parse_id(g).with_context(|| format!("bad address '{g}'"))?;
    let p = app.project();
    ensure!(p.groups.iter().any(|x| x.id == id), "no group:{id}. Groups: {}", p.groups.iter().map(|g| format!("group:{} {}", g.id, g.name)).collect::<Vec<_>>().join(", "));
    Ok(Some(id))
}
/// What is in use into its place among the versions (they begin with it): its index.
fn group_slots(g: &mut GradeGroup) -> usize {
    let now = |g: &GradeGroup| GroupVersion { name: g.version.clone(), pre: g.pre.clone(), post: g.post.clone() };
    if g.versions.is_empty() && g.version.is_empty() {
        g.version = "1".into()
    }
    let v = now(g);
    match g.versions.iter().position(|x| sys::same_name(&x.name, &g.version)) {
        Some(i) => {
            g.versions[i] = v;
            i
        }
        None => {
            g.versions.push(v);
            g.versions.len() - 1
        }
    }
}
/// Versions of a group as they are now, and which is in use.
pub fn group_state(g: &GradeGroup) -> (usize, Vec<GroupVersion>) {
    let mut g = g.clone();
    let cur = group_slots(&mut g);
    (cur, g.versions)
}
fn group_version(app: &App, a: &Args, id: Id) -> Result<Out> {
    let find = |p: &Project| p.groups.iter().position(|g| g.id == id).with_context(|| format!("no group:{id}"));
    if a.op() == "list" {
        let p = app.project();
        let mut g = p.groups[find(&p)?].clone();
        let cur = group_slots(&mut g);
        let nodes = |v: &GroupVersion| v.pre.iter().chain(&v.post).map(|g| g.nodes.len()).sum::<usize>();
        return Ok(json!({"group": format!("group:{id}"), "current": cur, "versions": g.versions.iter().enumerate().map(|(i, v)| json!({"index": i, "name": v.name, "nodes": nodes(v), "current": i == cur})).collect::<Vec<_>>()}).into());
    }
    let (_, info) = app.mutate(a, "Group version", |p| {
        let i = find(p)?;
        let g = &mut p.groups[i];
        let cur = group_slots(g);
        let n = g.versions.len();
        let index = |k: &str| -> Result<usize> {
            let i = a.i64(k).with_context(|| format!("{k} is required"))?;
            ensure!((0..n as i64).contains(&i), "no version {i}: the group has {n}");
            Ok(i as usize)
        };
        let taken = |g: &GradeGroup, name: &str| g.versions.iter().any(|v| sys::same_name(&v.name, name));
        let take = |g: &mut GradeGroup, i: usize| {
            let v = g.versions[i].clone();
            (g.version, g.pre, g.post) = (v.name, v.pre, v.post)
        };
        match a.op() {
            "add" => {
                let name = a.str("name").filter(|n| !n.is_empty() && !taken(g, n)).map(str::to_string).or_else(|| (1..).map(|i| i.to_string()).find(|n| !taken(g, n))).unwrap_or_default();
                g.versions.push(GroupVersion { name, ..g.versions[cur].clone() });
                take(g, n)
            }
            "select" => {
                let i = match a.i64("step") {
                    Some(k) => (cur as i64 + k).rem_euclid(n as i64) as usize,
                    None => index("index")?,
                };
                take(g, i)
            }
            "rename" => {
                let i = index("index")?;
                let name = a.need("name")?;
                ensure!(!name.is_empty() && g.versions.iter().enumerate().all(|(k, v)| k == i || !sys::same_name(&v.name, name)), "a version needs a name of its own");
                g.versions[i].name = name.into();
                if i == cur {
                    g.version = name.into()
                }
            }
            "move" => {
                let (i, to) = (index("index")?, index("to")?);
                let v = g.versions.remove(i);
                g.versions.insert(to, v)
            }
            _ => {
                let i = index("index")?;
                ensure!(n > 1, "the last version stays");
                g.versions.remove(i);
                if i == cur {
                    take(g, i.min(n - 2))
                }
            }
        }
        Ok(())
    })?;
    Ok(info.into())
}
fn version(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    if let Some(g) = versions_of_group(app, a)? {
        return group_version(app, a, g);
    }
    let seq = app.seq(a)?;
    if a.op() == "list" {
        let c = seq.clip(a.clip(view::clips_or_clip(a), app, &seq)?).context("no such clip")?.clone();
        let (cur, n) = version_state(&c);
        let name = |i: usize| c.versions.get(i).map(|g| g.name.clone()).or(c.grade.as_ref().map(|g| g.name.clone())).filter(|n| !n.is_empty()).unwrap_or_else(|| (i + 1).to_string());
        let nodes = |i: usize| if i == cur { c.grade.as_ref() } else { c.versions.get(i) }.map_or(0, |g| g.nodes.len());
        let p = app.project();
        let own = if c.shared.is_empty() { n } else { n - 1 };
        let mut o = json!({"current": if c.shared.is_empty() { json!(cur) } else { Value::Null }, "versions": (0..own).map(|i| json!({"index": i, "name": name(i), "nodes": nodes(i), "current": i == cur})).collect::<Vec<_>>()});
        if let Some(m) = p.media.get(&c.media).filter(|m| c.kind == ClipKind::Media && !m.grades.is_empty()) {
            o["shared"] = json!(m.grades.iter().map(|g| json!({"name": g.name, "nodes": g.nodes.len(), "current": g.name == c.shared, "default": g.name == m.default_grade, "clips": ed::users_of_shared(&p, m.id, &g.name).iter().map(|x| cid(x.1)).collect::<Vec<_>>()})).collect::<Vec<_>>())
        }
        return Ok(o.into());
    }
    let clips = if a.get("clips").is_some() { a.need_clips("clips", app, &seq)? } else { vec![a.clip("clip", app, &seq)?] };
    let clips = crate::applies::pictures(&seq, clips)?;
    if a.get("shared").is_some() || matches!(a.op(), "share" | "unshare" | "default") {
        return shared_version(app, a, &seq, clips);
    }
    let (_, info) = app.mutate(a, "Grade version", |p| {
        for id in &clips {
            ensure!(p.seq(seq.id).and_then(|s| s.find(*id)).is_some_and(|f| !f.0.locked), "the track of clip:{id} is locked: unlock it to edit it");
            if p.seq(seq.id).and_then(|s| s.clip(*id)).is_some_and(|c| c.grade.is_none()) {
                ed::mutate_grade(p, seq.id, *id, |_| Ok(()))?;
            }
            let c = p.clip_mut(seq.id, *id)?;
            let cur = version_slots(c);
            // in use is one that is shared: another one of its own is put in its place
            let shared = !c.shared.is_empty();
            if shared && matches!(a.op(), "add" | "select") {
                if a.op() == "add" {
                    let mut g = c.grade.as_deref().cloned().unwrap_or_default();
                    g.name = free_name(c, a.str("name").unwrap_or(""));
                    c.versions.push(std::sync::Arc::new(g))
                }
                c.shared.clear();
                ensure!(!c.versions.is_empty(), "clip:{id} has no version of its own: op=add makes one of what is in use, op=unshare keeps that");
                let n = c.versions.len();
                let i = match (a.op(), a.i64("step")) {
                    ("add", _) => n - 1,
                    (_, Some(k)) => (if k > 0 { k - 1 } else { k }).rem_euclid(n as i64) as usize,
                    _ => a.i64("index").filter(|i| (0..n as i64).contains(i)).with_context(|| format!("no version {}: the clip has {n}", a.i64("index").unwrap_or(-1)))? as usize,
                };
                take_version(c, i);
                continue;
            }
            let n = c.versions.len();
            let index = |k: &str| -> Result<usize> {
                let i = a.i64(k).with_context(|| format!("{k} is required"))?;
                ensure!((0..n as i64).contains(&i), "no version {i}: the clip has {n}");
                Ok(i as usize)
            };
            match a.op() {
                "add" => {
                    let mut g = c.versions[cur].as_ref().clone();
                    g.name = free_name(c, a.str("name").unwrap_or(""));
                    let g = std::sync::Arc::new(g);
                    c.versions.push(g.clone());
                    c.grade = Some(g)
                }
                "select" => {
                    let i = match a.i64("step") {
                        Some(k) => (cur as i64 + k).rem_euclid(n as i64) as usize,
                        None => index("index")?,
                    };
                    take_version(c, i)
                }
                "rename" => {
                    let i = index("index")?;
                    let name = a.need("name")?;
                    ensure!(!name.is_empty() && c.versions.iter().enumerate().all(|(k, v)| k == i || v.name != name), "a version needs a name of its own");
                    std::sync::Arc::make_mut(&mut c.versions[i]).name = name.into();
                    if i == cur {
                        c.grade = Some(c.versions[i].clone())
                    }
                }
                "move" => {
                    let (i, to) = (index("index")?, index("to")?);
                    let v = c.versions.remove(i);
                    c.versions.insert(to, v)
                }
                _ => {
                    let i = index("index")?;
                    ensure!(n > 1 || shared, "the last version stays");
                    c.versions.remove(i);
                    if i == cur {
                        take_version(c, i.min(n - 2))
                    }
                }
            }
        }
        Ok(())
    })?;
    Ok(info.into())
}

/// Versions that belong to the source of a clip: all clips of it that use one have the same grade.
fn shared_version(app: &App, a: &Args, seq: &SequenceRef, clips: Vec<Id>) -> Result<Out> {
    let name = a.str("shared").unwrap_or("").to_string();
    let p0 = app.project();
    let of = |p: &Project, c: Id| p.seq(seq.id).and_then(|s| s.clip(c)).cloned().with_context(|| format!("no clip:{c}"));
    let source = |c: Id| -> Result<Id> {
        let c = of(&p0, c)?;
        ensure!(c.kind == ClipKind::Media && p0.media.contains_key(&c.media), "clip:{} has no source that other clips could have", c.id);
        Ok(c.media)
    };
    // whose versions are meant: of one source
    let media = || -> Result<Id> {
        let all: std::collections::BTreeSet<Id> = clips.iter().map(|c| source(*c)).collect::<Result<_>>()?;
        ensure!(all.len() == 1, "these clips are of {} sources: name the clips of one", all.len());
        all.first().copied().context("no clip")
    };
    if a.op() == "share" {
        let mut seen: std::collections::BTreeMap<Id, Id> = Default::default();
        for c in &clips {
            if let Some(o) = seen.insert(source(*c)?, *c) {
                bail!("clip:{o} and clip:{c} are of one source: share one of them, then op=select with shared puts it in use in the other")
            }
        }
    }
    let (r, info) = app.mutate(a, "Shared version", |p| {
        let mut o = json!({});
        match a.op() {
            "share" => {
                ensure!(clips.len() == 1 || a.get("name").is_none(), "one name is for one clip: leave it out, and each gets one");
                let names = clips.iter().map(|c| Ok(json!({"clip": cid(*c), "media": mid(source(*c)?), "shared": ed::share_version(p, seq.id, *c, a.str("name").unwrap_or(""))?}))).collect::<Result<Vec<_>>>()?;
                o["shared"] = json!(names)
            }
            "select" => {
                for c in &clips {
                    let k = p.clip_mut(seq.id, *c)?;
                    if k.shared.is_empty() && k.grade.is_some() {
                        version_slots(k);
                    }
                    ed::use_shared(p, seq.id, *c, &name)?
                }
            }
            "unshare" => {
                let mut n = 0;
                for c in &clips {
                    ensure!(p.seq(seq.id).and_then(|s| s.find(*c)).is_some_and(|f| !f.0.locked), "the track of clip:{c} is locked: unlock it to edit it");
                    let k = p.clip_mut(seq.id, *c)?;
                    if k.shared.is_empty() {
                        continue;
                    }
                    let want = std::mem::take(&mut k.shared);
                    let name = free_name(k, &want);
                    if let Some(g) = &mut k.grade {
                        std::sync::Arc::make_mut(g).name = name
                    }
                    n += 1
                }
                ensure!(n > 0, "none of these clips uses a shared version");
            }
            "remove" => o["kept_by"] = json!(ed::remove_shared(p, media()?, &name)?),
            "rename" => ed::rename_shared(p, media()?, &name, a.need("name")?)?,
            "default" => {
                let m = media()?;
                let x = p.media.get(&m).context("no such media")?;
                let found = x.grades.iter().find(|g| sys::same_name(&g.name, &name)).map(|g| g.name.clone());
                ensure!(name.is_empty() || found.is_some(), "'{}' has no shared version '{name}'", x.name);
                std::sync::Arc::make_mut(p.media.get_mut(&m).context("no such media")?).default_grade = found.unwrap_or_default()
            }
            op => bail!("op={op} does not take shared"),
        }
        Ok(o)
    })?;
    Ok(with(info, r).into())
}
// ------------------------------------------------------------------ groups
fn group(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    if a.op() == "list" {
        let p = app.project();
        let clips = |g: Id| seq.video.iter().flat_map(|t| t.clips.iter()).filter(|c| c.group == g).map(|c| cid(c.id)).collect::<Vec<_>>();
        return Ok(json!({"groups": p.groups.iter().map(|g| json!({"group": format!("group:{}", g.id), "name": g.name, "clips": clips(g.id), "used_in": crate::shared::users_json(&crate::shared::users(&p, g.id)), "before": g.pre.as_ref().map(|g| g.nodes.len()), "after": g.post.as_ref().map(|g| g.nodes.len())})).collect::<Vec<_>>()}).into());
    }
    let clips = if matches!(a.op(), "add" | "remove") { crate::applies::pictures(&seq, a.need_clips("clips", app, &seq)?)? } else { vec![] };
    let gid = a.opt_id("group")?;
    if a.op() == "split" {
        return split_group(app, a, &seq, gid);
    }
    if a.op() == "collapse" {
        return collapse_group(app, a, &seq, gid);
    }
    let (r, info) = app.mutate(a, &format!("Group {}", a.op()), |p| {
        Ok(match a.op() {
            "add" => {
                let id = ed::group_clips(p, seq.id, &clips, gid, a.str("name").unwrap_or(""))?;
                // photos of a set are developed together: what they share is there at once
                if seq.album && p.groups.iter().any(|g| g.id == id && g.post.is_none()) {
                    let look = Some(std::sync::Arc::new(ed::default_grade(p)));
                    p.groups.iter_mut().filter(|g| g.id == id).for_each(|g| g.post = look.clone())
                }
                json!({"group": format!("group:{id}")})
            }
            "remove" => {
                ed::ungroup_clips(p, seq.id, &clips)?;
                Value::Null
            }
            "rename" => {
                let id = gid.context("group is required")?;
                p.groups.iter_mut().find(|g| g.id == id).with_context(|| format!("no group:{id}"))?.name = a.need("name")?.into();
                Value::Null
            }
            _ => {
                let id = gid.context("group is required")?;
                let after = a.str("side") == Some("after");
                let i = p.groups.iter().position(|g| g.id == id).with_context(|| format!("no group:{id}"))?;
                if if after { p.groups[i].post.is_none() } else { p.groups[i].pre.is_none() } {
                    let g = Some(std::sync::Arc::new(ed::default_grade(p)));
                    if after { p.groups[i].post = g } else { p.groups[i].pre = g }
                }
                let g = if after { &p.groups[i].post } else { &p.groups[i].pre };
                json!({"nodes": g.iter().flat_map(|g| &g.nodes).map(|n| format!("node:{id}/{}", n.id)).collect::<Vec<_>>()})
            }
        })
    })?;
    // what masks of a set look for is looked for in every photo that joins it
    if a.op() == "add" && seq.album && !app.rehearsing(a) {
        super::photo::parts::find(app, c, &clips.iter().map(|k| (seq.id, *k)).collect::<Vec<_>>())
    }
    Ok(with(info, r).into())
}

fn collapse_group(app: &App, a: &Args, seq: &SequenceRef, gid: Option<Id>) -> Result<Out> {
    if let Some(g) = gid {
        ensure!(app.project().groups.iter().any(|x| x.id == g), "no group:{g}")
    }
    let clips = match a.get("clips") {
        Some(_) => crate::applies::pictures(seq, a.need_clips("clips", app, seq)?)?,
        None => seq.video.iter().flat_map(|t| &t.clips).filter(|c| gid.is_some() && Some(c.group) == gid).map(|c| c.id).collect(),
    };
    let clips: Vec<Id> = clips.into_iter().filter(|i| seq.clip(*i).is_some_and(|c| c.group != 0 && gid.is_none_or(|g| c.group == g))).collect();
    ensure!(!clips.is_empty(), "no clip of these is in {}; nothing was changed", gid.map_or("a group".into(), |g| format!("group:{g}")));
    let (r, info) = app.mutate(a, "Collapse group", |p| ed::collapse_groups(p, seq.id, &clips))?;
    let mut o = json!({"collapsed": r.0.iter().map(|i| cid(*i)).collect::<Vec<_>>()});
    if !r.1.is_empty() {
        o["own_grade_stays_off"] = json!(r.1.iter().map(|i| cid(*i)).collect::<Vec<_>>())
    }
    Ok(with(info, o).into())
}
fn split_group(app: &App, a: &Args, seq: &SequenceRef, gid: Option<Id>) -> Result<Out> {
    if let Some(g) = gid {
        ensure!(app.project().groups.iter().any(|x| x.id == g), "no group:{g}")
    }
    let clips = match a.get("clips") {
        Some(_) => crate::applies::pictures(seq, a.need_clips("clips", app, seq)?)?,
        None => seq.video.iter().flat_map(|t| &t.clips).map(|c| c.id).collect(),
    };
    let clips: Vec<Id> = clips.into_iter().filter(|i| seq.clip(*i).is_some_and(|c| c.group != 0 && gid.is_none_or(|g| c.group == g))).collect();
    ensure!(!clips.is_empty(), "no clip of these is in {}; nothing was changed", gid.map_or("a group".into(), |g| format!("group:{g}")));
    let (r, info) = app.mutate(a, "Split group", |p| {
        let v = ed::split_groups(p, seq.id, &clips, a.str("name").unwrap_or(""))?;
        ensure!(!v.is_empty(), "no other clip is in the group of these: it is theirs alone already; nothing was changed");
        let nodes = |g: Id, x: &Option<Arc<Grade>>| x.iter().flat_map(|x| &x.nodes).map(|n| format!("node:{g}/{}", n.id)).collect::<Vec<_>>();
        Ok(v.iter()
            .filter_map(|(old, new, c)| {
                let g = p.groups.iter().find(|x| x.id == *new)?;
                Some(json!({"of": format!("group:{old}"), "group": format!("group:{new}"), "name": g.name, "clips": c.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "before": nodes(*new, &g.pre), "after": nodes(*new, &g.post)}))
            })
            .collect::<Vec<_>>())
    })?;
    Ok(with(info, json!({"split": r})).into())
}

// ------------------------------------------------------------------ saved grades: looks that live in files and serve every project
pub(in crate::tools) const SAVED_EXT: &str = "pgrade";
pub fn grades_dir() -> std::path::PathBuf {
    support_dir().join("Grades")
}
/// Album of the nine memories: places for the grade of now, which a key fills and a key puts back, in every project.
const MEMORIES: &str = "Memories";
pub fn memory_path(n: u32) -> std::path::PathBuf {
    grades_dir().join(MEMORIES).join(format!("Memory {n}.{SAVED_EXT}"))
}
/// The memory that a file of the library is.
fn memory_of(p: &std::path::Path) -> Option<u32> {
    (1..=9).find(|n| memory_path(*n) == p)
}
fn memory(a: &Args) -> Result<Option<u32>> {
    let Some(n) = a.f64("memory") else { return Ok(None) };
    ensure!(n.fract() == 0.0 && (1.0..=9.0).contains(&n), "memory is one of nine places, 1 to 9, not {n}");
    Ok(Some(n as u32))
}
/// A file of the library, with its picture, out of it and kept: where.
fn put_aside(p: &std::path::Path) -> Result<std::path::PathBuf> {
    let root = grades_dir();
    let aside = root.join(".Removed").join(p.strip_prefix(&root).unwrap_or(p));
    std::fs::create_dir_all(aside.parent().unwrap_or(&root))?;
    let aside = pn_engine::job::free_path(&aside);
    move_saved(p, &aside)?;
    Ok(aside)
}
fn move_saved(from: &std::path::Path, to: &std::path::Path) -> Result<()> {
    if from.exists() {
        sys::rename_new(from, to).with_context(|| format!("cannot move {}", from.display()))?;
    }
    let _ = sys::rename_new(&from.with_extension("jpg"), &to.with_extension("jpg"));
    Ok(())
}
fn file_safe(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || matches!(c, '/' | ':' | '\\') { '_' } else { c }).collect();
    let t = t.trim().trim_start_matches('.').to_string();
    if t.is_empty() { "Grade".into() } else { t.chars().take(80).collect() }
}
/// The version of a saved grade since which its expressions say contrast and saturation of a node as they are said now (G-52a), in `now` beside `link`,
/// which says them for 0.4.x (it shares the library and reads every version alike).
const SAVED_NUMBERS: u64 = 2;
fn apart(p: &Project) -> pn_model::older_numbers::Apart<'_> {
    pn_model::older_numbers::Apart::of(p)
}
/// Nodes that 0.4.x copied (also from a film of minor 8 that it opened) into `into`: their expressions that came without the one of now are said in the
/// numbers of now, and what they read of other nodes as those are in `into`.
fn of_04<'a>(nodes: impl IntoIterator<Item = &'a mut Node>, into: &Project) {
    pn_model::older_numbers::nodes_of_04(nodes, into, None);
}
/// A saved grade by its file: the grade, the effects and the colour spaces that it brings.
pub(in crate::tools) fn saved(path: &str, into: &Project) -> Result<(Grade, Vec<Effect>, Vec<pn_model::own_spaces::OwnSpace>)> {
    let path = saved_path(path)?;
    crate::makers::file_used("Grades", &path);
    let (_, g, spaces) = load_grade(&path, into)?;
    Ok((g, saved_effects(&path), spaces))
}
/// Only files of the library may be loaded or deleted by this tool.
fn saved_path(s: &str) -> Result<std::path::PathBuf> {
    let p = abs_path(s);
    ensure!(p.extension().is_some_and(|e| e == SAVED_EXT), "{} is not a saved grade (.{SAVED_EXT})", p.display());
    ensure!(p.exists(), "no saved grade at {}", p.display());
    Ok(p)
}
/// A saved grade, for `into`.
fn load_grade(p: &std::path::Path, into: &Project) -> Result<(String, Grade, Vec<pn_model::own_spaces::OwnSpace>)> {
    let v: Value = serde_json::from_str(&pn_base::bounded::text(p, pn_base::bounded::DOCUMENT)?).with_context(|| format!("{} is not a saved grade", p.display()))?;
    ensure!(v["format"] == "pounce-grade", "{} is not a saved grade", p.display());
    let mut g: Grade = serde_json::from_value(v["grade"].clone()).with_context(|| format!("{} is damaged", p.display()))?;
    // (one of 0.4.x said contrast and saturation of a node otherwise in its expressions, and so does one of now that 0.4.x saved again: every expression that
    // came without the one of now)
    pn_model::older_numbers::nodes_of_04(g.nodes.iter_mut(), into, None);
    ensure!(ed::topo_order(&g).is_some() && !g.nodes.is_empty(), "{} holds no usable node graph", p.display());
    let name = v["name"].as_str().map(str::to_string).unwrap_or_else(|| file_stem(&p.to_string_lossy()).to_string());
    let mut spaces: Vec<pn_model::own_spaces::OwnSpace> = v["spaces"].as_array().into_iter().flatten().take(pn_model::own_spaces::MOST).filter_map(|s| serde_json::from_value(s.clone()).ok()).filter(pn_model::own_spaces::sound).collect();
    spaces.dedup_by(|a, b| a.id == b.id);
    Ok((name, g, spaces))
}
/// Effects that a saved grade of a photo has beside its nodes.
fn saved_effects(p: &std::path::Path) -> Vec<Effect> {
    let v = pn_base::bounded::text(p, pn_base::bounded::DOCUMENT).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or_default();
    v["effects"].as_array().into_iter().flatten().filter_map(|e| serde_json::from_value::<Effect>(e.clone()).ok()).filter(|e| pn_model::schemas::video_fx(&e.kind).is_some()).collect()
}
/// A look from elsewhere comes into the library. One that is there already, the same in every number, is that one.
pub(super) fn keep_look(album: &str, name: &str, g: &Grade, fx: &[Effect], working: &str) -> Result<std::path::PathBuf> {
    let (dir, name) = (grades_dir().join(file_safe(album)), file_safe(name));
    std::fs::create_dir_all(&dir)?;
    // (numbers of nodes are those of the project that was open)
    let plain = |v: &Value| { let mut g: Grade = serde_json::from_value(v.clone()).unwrap_or_default(); let mut e = 0; let ids: std::collections::HashMap<Id, Id> = g.nodes.iter().map(|n| { e += 1; (n.id, e) }).collect(); g.output = ids.get(&g.output).copied().unwrap_or(0); g.nodes.iter_mut().for_each(|n| { n.id = ids[&n.id]; n.inputs.iter_mut().for_each(|i| *i = ids.get(i).copied().unwrap_or(0)); n.windows.iter_mut().for_each(|w| w.id = 0) }); json!(g) };
    let kept = ed::own_nodes(g);
    let mut i = 0;
    loop {
        i += 1;
        let path = dir.join(if i == 1 { format!("{name}.{SAVED_EXT}") } else { format!("{name} {i}.{SAVED_EXT}") });
        if let Some(v) = pn_base::bounded::text(&path, pn_base::bounded::DOCUMENT).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            if plain(&v["grade"]) == plain(&json!(kept)) && saved_effects(&path) == fx {
                return Ok(path);
            }
        }
        if path.exists() || path.with_extension("jpg").exists() {
            continue;
        }
        // (what versions before 8 read of its expressions: as a grade of no project says them)
        let grade = apart(&Project::default()).grade(&kept, None).write(|| serde_json::to_value(&kept))?;
        let mut body = json!({"format": "pounce-grade", "version": SAVED_NUMBERS, "name": file_stem(&path.to_string_lossy()), "working": working, "grade": grade});
        if !fx.is_empty() {
            body["effects"] = json!(fx)
        }
        match write_own(&path, serde_json::to_string_pretty(&body)?.as_bytes(), Taken::Fail) {
            Ok(path) => return Ok(path),
            Err(_) if path.exists() => {}
            Err(e) => return Err(e),
        }
    }
}
/// One saved grade.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct SavedGrade {
    pub path: std::path::PathBuf,
    pub name: String,
    pub album: String,
    /// Picture of the frame it was saved from.
    pub image: Option<std::path::PathBuf>,
    /// One of the nine places that a key fills.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory: Option<u32>,
}
/// Files of the library, sorted by album and name; contents are read when one is used.
pub fn saved_grades() -> Vec<SavedGrade> {
    let root = grades_dir();
    let mut out = vec![];
    let mut scan = |dir: &std::path::Path, album: &str, dirs: &mut Vec<std::path::PathBuf>| {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if !e.file_name().to_string_lossy().starts_with('.') {
                    dirs.push(p);
                }
            } else if p.extension().is_some_and(|e| e == SAVED_EXT) {
                let image = Some(p.with_extension("jpg")).filter(|i| i.exists());
                out.push(SavedGrade { name: file_stem(&p.to_string_lossy()).to_string(), album: album.into(), image, memory: memory_of(&p), path: p });
            }
        }
    };
    let mut albums = vec![];
    scan(&root, "", &mut albums);
    for d in albums {
        let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        scan(&d, &name, &mut vec![]);
    }
    out.sort_by(|a, b| (&a.album, &a.name).cmp(&(&b.album, &b.name)));
    out
}
fn save_grade(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let c = seq.clip(a.clip("clip", app, seq)?).context("no such clip")?.clone();
    // (a photo is kept as it is seen: with what its group does)
    let (g, fx) = match seq.album {
        true => super::photo::copy::kept(&app.project(), seq, &c)?,
        false => (c.grade.as_deref().cloned(), vec![]),
    };
    let g = g.with_context(|| format!("clip:{} has no grade to save", c.id))?;
    let own = if c.kind == ClipKind::Media { file_stem(&c.name) } else { c.name.as_str() };
    let asked = a.str("name").filter(|n| !n.trim().is_empty());
    let name = file_safe(asked.unwrap_or(own));
    if asked.is_some_and(|n| n != name) {
        crate::value::warn(format!("the name was made one for a file of at most 80 characters: '{name}'"))
    }
    let place = memory(a)?;
    let mut dir = grades_dir();
    if let Some(al) = a.str("album").filter(|s| !s.trim().is_empty()) {
        let safe = file_safe(al);
        if safe != al {
            crate::value::warn(format!("the album was made a name for a folder of at most 80 characters: '{safe}'"))
        }
        dir = dir.join(safe);
    }
    std::fs::create_dir_all(&dir)?;
    let t = match a.time("at", app, seq)? {
        Some(t) => crate::there::within(seq, &c, t)?,
        None => c.start + c.dur / 2,
    };
    let p = app.project();
    // a memory takes what it is given: what was in it is kept aside, and is back in it if the new one cannot be written
    let mut aside = None;
    if let Some(n) = place {
        let path = memory_path(n);
        std::fs::create_dir_all(grades_dir().join(MEMORIES))?;
        let had = path.exists();
        if had || path.with_extension("jpg").exists() {
            aside = Some(put_aside(&path)?).filter(|_| had)
        }
    }
    let mut kept = ed::own_nodes(&g);
    let mattes = pn_model::mattes::without(&mut kept);
    // never over another look, nor over a picture that somebody put there; a name that another session takes in this moment is its own
    let mut i = 0;
    let path = loop {
        i += 1;
        let path = match place {
            Some(n) => memory_path(n),
            None => dir.join(if i == 1 { format!("{name}.{SAVED_EXT}") } else { format!("{name} {i}.{SAVED_EXT}") }),
        };
        if path.exists() || path.with_extension("jpg").exists() {
            continue;
        }
        // (0.4.x shares the library: what it reads of the expressions is said in its numbers, `now` beside it, as in a film)
        let grade = apart(&p).grade(&kept, Some(c.id)).write(|| serde_json::to_value(&kept))?;
        let body = json!({"format": "pounce-grade", "version": SAVED_NUMBERS, "name": file_stem(&path.to_string_lossy()), "working": p.color.working, "grade": grade});
        let mut body = body;
        // (what it names of one's own is the same on another Mac)
        let spaces = pn_model::own_spaces::definitions(&pn_model::own_spaces::of_one_grade(&g));
        if !spaces.is_empty() {
            body["spaces"] = json!(spaces)
        }
        if !fx.is_empty() {
            body["effects"] = json!(fx)
        }
        match write_own(&path, serde_json::to_string_pretty(&body)?.as_bytes(), Taken::Fail) {
            Ok(path) => break path,
            Err(_) if path.exists() && place.is_none() => {}
            Err(e) => {
                if let Some(old) = &aside {
                    let _ = move_saved(old, &path);
                }
                return Err(e);
            }
        }
    };
    if mattes > 0 {
        crate::value::warn(format!("{mattes} external matte(s) are of this project and are not in the look"))
    }
    // (who made it, and the agents of the colour of the clip that it was made of: what is made of it later is theirs too)
    crate::makers::file_kept("Grades", &path, &crate::makers::agents_of(&c.by_ai, &["colour"]));
    let shown = file_stem(&path.to_string_lossy()).to_string();
    let (w, h) = pn_engine::Engine::fit_size(seq, 480, 480);
    let o = pn_render::RenderOpts { only: Some(c.id), ..pn_render::RenderOpts::new(w, h) };
    // without a picture the grade is kept all the same
    if let Some(p) = picture(app, seq, t, &o).ok().filter(|p| p.to_keep().is_ok()) {
        let _ = pn_media::save_image(&path.with_extension("jpg"), &p.image, pn_media::ImageFormat::Jpeg, 0.86);
    }
    if !seq.album {
        leaves::group_is_not_taken(&p, &c, "the saved grade holds")
    }
    // (the group is not in it)
    leaves::without_luts(&p, [&std::sync::Arc::new(Clip { group: 0, ..(*c).clone() })], "is shown, and its grade was saved,");
    let mut j = json!({"path": path, "name": shown, "nodes": g.nodes.len()});
    if let Some(n) = place {
        j["memory"] = json!(n);
    }
    if let Some(old) = aside {
        j["kept_aside"] = json!(old);
    }
    Ok(j.into())
}
fn picture(app: &App, seq: &SequenceRef, t: Time, o: &pn_render::RenderOpts) -> Result<pn_engine::Picture> {
    view::shot_for_file(app, seq, t, o)
}
fn still(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    match a.op() {
        "list" => return Ok(json!({"stills": app.project().stills.iter().map(|s| json!({"id": s.id, "name": s.name, "album": s.album, "clip": cid(s.source_clip), "image": s.image_path, "nodes": s.grade.nodes.len()})).collect::<Vec<_>>()}).into()),
        "apply" => {
            let id = a.id("id")?;
            let p = app.project();
            let g = p.stills.iter().find(|s| s.id == id).ok_or_else(|| crate::there::no_still(&p, id))?.grade_for((seq.width, seq.height));
            let cl = crate::applies::pictures(&seq, a.need_clips("clips", app, &seq)?)?;
            let (_, i) = app.mutate(a, "Apply still", |p| super::photo::copy::dress(p, seq.id, &cl, &g, None))?;
            leaves::group_goes_on(&app.project(), &cl);
            return Ok(i.into());
        }
        "remove" => {
            let id = a.id("id")?;
            let (_, i) = app.mutate(a, "Remove still", |p| {
                let n = p.stills.len();
                p.stills.retain(|s| s.id != id);
                ensure!(p.stills.len() < n, "no still:{id}");
                Ok(())
            })?;
            return Ok(i.into());
        }
        "set" => {
            let id = a.id("id")?;
            let (_, i) = app.mutate(a, "Set still", |p| {
                let s = p.stills.iter_mut().find(|s| s.id == id).with_context(|| format!("no still:{id}"))?;
                if let Some(n) = a.str("name") {
                    s.name = n.into()
                }
                if let Some(n) = a.str("album") {
                    s.album = n.into()
                }
                Ok(())
            })?;
            return Ok(i.into());
        }
        _ => {}
    }
    let (clip, t) = match a.get("clip") {
        Some(_) => {
            let c = seq.clip(a.clip("clip", app, &seq)?).context("no such clip")?.clone();
            let t = match a.time("at", app, &seq)? {
                Some(t) => crate::there::within(&seq, &c, t)?,
                None => c.start + c.dur / 2,
            };
            (c, t)
        }
        None => {
            let t = a.time("at", app, &seq)?.map_or(Ok(app.playhead(&seq)), |t| crate::there::inside(&seq, t))?;
            let c = seq.video.iter().rev().find_map(|tr| tr.at(t).map(|x| x.1.clone())).with_context(|| format!("no clip there: nothing lies at {} in '{}'", tc(&seq, t), seq.name))?;
            (c, t)
        }
    };
    let dir = places::folder(&app.project(), &app.project().folders.stills).unwrap_or_else(|| support_dir().join("Stills").join(&app.project().uuid));
    let dry = a.bool("dry_run") == Some(true);
    if !dry {
        std::fs::create_dir_all(&dir)?;
    }
    let (w, h) = pn_engine::Engine::fit_size(&seq, 1920, 1080);
    let pic = picture(app, &seq, t, &pn_render::RenderOpts::new(w, h))?;
    pn_engine::drawn(&pic.info)?;
    // the picture is there before the still is: nobody looks for a file that is being written
    let path = (1..).map(|i| dir.join(format!("{:x}-{i}.png", img_stamp(&clip, t)))).find(|p| !p.exists()).context("no free name")?.to_string_lossy().into_owned();
    if !dry {
        pn_media::save_image(std::path::Path::new(&path), &pic.image, pn_media::ImageFormat::Png16, 1.0)?;
    }
    let made = app.mutate(a, "Grab still", |p| {
        let id = p.new_id();
        p.stills.push(Still {
            id,
            name: a.str("name").map(Into::into).unwrap_or(format!("{} {}", clip.name, tc(&seq, t))),
            album: a.str("album").unwrap_or("").into(),
            grade: clip.grade.clone().unwrap_or_default(),
            image_path: path.clone(),
            source_clip: clip.id,
            time: t,
            frame: (seq.width, seq.height),
            sizing: Default::default(),
        });
        Ok(id)
    });
    let (id, info) = made.inspect_err(|_| {
        output::unmake(std::path::Path::new(&path));
    })?;
    let mut o = with(info, json!({"id": id, "image": path, "clip": cid(clip.id), "at": time_json(&seq, t)}));
    leaves::group_is_not_taken(&app.project(), &clip, "the still holds");
    leaves::without_luts_at(&app.project(), &seq, t, "is shown in the still");
    // the grade is kept all the same
    view::told(&mut o, &pic);
    Ok(o.into())
}
fn frame_of(p: &Project, seq: Id) -> (u32, u32) {
    p.seq(seq).map_or((0, 0), |s| (s.width, s.height))
}
/// Nodes that were copied, for a timeline that may have another size.
fn fitted(app: &App, p: &Project, seq: Id, nodes: Vec<Node>) -> Vec<Node> {
    let from = serde_json::from_value(app.clipboard()["frame"].clone()).unwrap_or(frame_of(p, seq));
    ed::grade_into(&Grade { nodes, ..Default::default() }, from, frame_of(p, seq)).nodes
}
fn img_stamp(c: &Clip, t: Time) -> u64 {
    hash64(&t.0.to_le_bytes(), c.id)
}
