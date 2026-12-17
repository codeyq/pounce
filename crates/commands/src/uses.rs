//! Which arguments an operation uses. A tool has the arguments of all of its operations; one that the operation does not use is not dropped without a
//! word: the call is refused, and says which operations take it. So are two arguments of which only one can be meant, and an operation that has
//! nothing to do. (What the window sends besides for its own use is left alone: agents and the command line are asked.)
use crate::*;

/// Taken by every operation of a tool that has them.
const ALL: &[&str] = &["op", "timeline", "dry_run", "expect_rev", "label"];
/// tool, then every operation with the arguments that it uses besides.
pub(crate) const USES: &[(&str, &[(&str, &str)])] = &[
    ("ui_control", &[
        ("play", "speed review"), ("pause", ""), ("seek", "at"), ("step", "frames"), ("state", ""), ("page", "name"), ("select", "clips objects"), ("command", "id value"), ("menu", "objects"), ("act", "path gesture value"), ("gesture", "kind path value"),
        ("script", "value path"), ("set_view", "values"), ("scopes", "values"), ("split", "mode value"), ("stack", "seqs"),
    ]),
    ("project", &[
        ("new", "name path rate size overwrite discard beside"), ("open", "path version discard beside readonly recovery"), ("save", "path overwrite"), ("save_as", "path overwrite"), ("close", "discard id"), ("autosave", ""),
        ("recover", "path discard"), ("validate", ""), ("save_copy", "path overwrite"), ("versions", "path"), ("restore", "path discard"), ("archive", "path media"), ("take_over", ""), ("recent", ""), ("recent_remove", "path"), ("forget", "path discard"),
        ("activate", "id"), ("opened", ""), ("copy", "ids"), ("paste", "bin"), ("revert", "discard"), ("merge", "base a b resolve prefer path overwrite discard"), ("seal", "on"),
    ]),
    ("project_settings", &[("get", ""), ("set", "values")]),
    ("history", &[("list", "limit actor state"), ("undo", "count actor state"), ("redo", "count actor state"), ("jump", "index state"),
        ("revert", "index"), ("log", "actor tool changes failed limit before format"), ("export_log", "actor tool changes failed path overwrite"), ("runs", "limit"), ("steps", "run"), ("replay", "run step move"),
    ]),
    ("media_set", &[
        ("set", "ids values"), ("mark", "ids in out sound_in sound_out"), ("transform", "ids mode lut lut_input lut_output lut_mix look look_mix"), ("trash", "ids"), ("restore", "ids bin"), ("trash_empty", ""),
        ("remove", "ids force"), ("duplicate", "ids bin"), ("order", "ids by before after"), ("bin_create", "name parent query"), ("bin_set", "bin name parent color query enabled"), ("bin_rename", "bin name"),
        ("bin_remove", "bin ids"), ("bin_move", "ids bin"), ("bin_auto", "kinds"),
    ]),
    ("media_relink", &[("list", ""), ("suggest", "folders ids match"), ("auto", "folders ids match loose"), ("set", "id path"), ("along", "ids paths")]),
    ("media_browse", &[("volumes", ""), ("list", "path deep text limit"), ("info", "path"), ("luts", "text limit"), ("suggest", "ids space camera limit")]),
    ("prefs", &[
        ("get", "keys text"), ("set", "values"), ("reset", "keys"), ("presets", ""), ("preset_save", "name values overwrite"), ("preset_load", "name"), ("preset_remove", "name"),
        ("export", "path name overwrite"), ("import", "path keep overwrite"),
        ("keymap_get", "keys text"), ("keymap_set", "values take"), ("keymap_preset", "name"), ("keymap_export", "path overwrite"), ("keymap_import", "path"),
    ]),
    ("media_analyze", &[
        ("scene_cuts", "ids sensitivity"), ("shots", "ids sensitivity"), ("split_at_cuts", "clips sensitivity handles cuts"), ("subclips", "ids sensitivity cuts bin"), ("quality", "ids clips from to step write"), ("best_frames", "ids clips from to step count"),
        ("shot_type", "ids clips from to step write"), ("faces", "ids clips from to step names"), ("ocr", "ids clips from to step languages write"), ("slate", "ids clips from to step languages window write"),
        ("objects", "ids clips from to step count write"), ("look", "ids clips from to step languages count write"), ("takes", "ids lines"), ("reframe", "ids clips from to step aspect margin max_zoom pan tilt"), ("palette", "at count add dur"), ("sound", "ids clips from to write"), ("ltc", "ids channel from to write"),
    ]),
    ("media_proxy", &[
        ("generate", "ids height codec only_hard overwrite"), ("attach", "ids path"), ("remove", "ids"), ("status", "ids"), ("relink", "folder ids"), ("mode", "prefer"), ("optimize", "ids"), ("clear", "ids"), ("auto", "on"), ("watch", "folder on"),
    ]),
    ("media_transcode", &[("start", "ids codec to replace deblur"), ("status", "")]),
    ("motion_track", &[
        ("run", "target model direction at range from to write points partial leave_out add"), ("point", "clip points at direction range from to every adapt export"), ("planar", "clip points at direction range from to every motion occluder"), ("clear", "target"),
        ("features", "target at model leave_out add"), ("frame_mode", "target at center factor angle"), ("node", "target clip points at direction range from to partial loader patterns motion occluder adapt steady"), ("attach", "clip target points at direction range from to partial loader follower offset scale rotate occlude"), ("surface", "target clip points at from to"), ("camera", "target clip from to loader fov lens leave_out"),
    ]),
    ("stabilize", &[
        ("analyze", "clips mode smooth lock max_zoom zoom_mode rolling_shutter strength zoom handles again focal sync"), ("set", "clips mode smooth lock max_zoom zoom_mode rolling_shutter strength zoom"), ("remove", "clips"), ("get", "clips"),
        ("reframe", "clips margin max_zoom pan tilt step aspect subject point at"), ("dolly", "clips step"), ("screen", "clips zoom step"),
    ]),
    ("immersive", &[
        ("view", "at yaw pitch fov eye width format"), ("viewer", "on yaw pitch fov eye"), ("reframe", "clips yaw pitch roll fov at"), ("turn", "clips yaw pitch roll at"), ("place", "clips yaw pitch roll fov at"), ("off", "clips"), ("stereo", "clips convergence swap up roll size window_left window_right at"), ("align", "clips at converge"), ("pair", "left right offset"), ("patch", "clips yaw pitch fov"), ("get", "clips"), ("author", "path"),
    ]),
    ("photo", &[
        ("album", "name album ids take_out size apart plain"), ("list", "album text limit order reverse folded"), ("get", "album ids"), ("group", "album ids alike even"), ("auto", "album ids"), ("tone", "album ids alone"), ("point", "album ids xy node hue saturation luminance range off remove_it alone"), ("edit", "album ids values alone"),
        ("mask", "album ids part points pressure mask again also join values amount invert tones width pick remove_it radius soft flow erase to_edges name alone"), ("repair", "album ids how points source radius soft amount spot off again whole remove_it sensitivity alone"),
        ("tag", "album ids rating color flags notes add remove title artist copyright"),
        ("export", "album ids folder format within quality space name metadata location artist copyright overwrite presets sharpen sharpness watermark watermark_position watermark_size watermark_opacity border border_shape border_words again hdr"),
        ("paste", "album ids from what alone"), ("reset", "album ids what alone"), ("duplicate", "album ids"), ("sidecar_read", "album ids"), ("sidecar_write", "album ids folder"), ("export_look", "album ids preset within sharpen sharpness watermark watermark_position watermark_size watermark_opacity border border_shape border_words"), ("export_presets", ""), ("export_save", "preset values overwrite"), ("export_remove", "preset"), ("incoming", "folder limit"), ("merge", "album ids kind projection edges folder overwrite"), ("denoise", "album ids amount folder overwrite"), ("enlarge", "album ids folder overwrite"), ("sharpest", "album ids"), ("join", "album ids to"), ("leave", "album ids as_seen"), ("ingest", "album paths to name also new_album ratings apart plain"), ("proof", "album ids space profile"), ("print", "album ids path paper margin columns rows names title profile space perceptual dpi sharpen sharpness overwrite book language"), ("collage", "album ids path shape gap round background columns within quality overwrite"), ("tiles", "album ids folder columns rows shape within quality overwrite"), ("gallery", "album ids folder title within captions info dark quality overwrite"), ("negative", "album ids film base off"), ("document", "album ids folder document background sheet overwrite"), ("cutout", "album ids folder overwrite"), ("take_over", "album ids path folder again plain"), ("follow", "album folder new_album plain stop values"), ("history", "album ids"), ("go_back", "album ids step alone"), ("locate", "album ids at track offset minutes off")]),
    ("sizing", &[("get", "clip at"), ("presets", ""), ("save", "target targets place name at overwrite"), ("apply", "target targets place name"), ("reset", "target targets place"), ("preset_remove", "name")]),
    ("lens", &[("analyze", "clips at"), ("save", "clip name"), ("apply", "clips"), ("list", "text")]),
    ("mask", &[
        ("object", "clip subject at point text from to handles target shape size"), ("cut_out", "clip at above edge color"), ("wipe", "target subject point at size"), ("paint", "target points pressure radius soft flow erase to_edges at from to"), ("paint_clear", "target at"), ("make", "clip target subject again"), ("list", "clip"), ("remove", "files"),
        ("add", "target shape points smooth op_with invert opacity feather expand enabled point at"), ("set", "target shape points smooth key at op_with invert opacity feather expand enabled"), ("delete", "target shape"),
        ("place", "target values key at"), ("get", "target"),
    ]),
    ("timeline", &[
        ("create", "name rate size video_tracks audio_tracks values"), ("from_media", "media name"), ("activate", "name"), ("rename", "name"), ("duplicate", "name"), ("delete", ""), ("set_range", "in out sound_in sound_out"), ("clear_range", ""), ("settings", "values"), ("cleanup", "arrange clips remove_empty"), ("merge", "from changes"), ("guides", "guides"),
    ]),
    ("edit", &[
        ("split", "at tracks clips linked from to"), ("delete", "clips linked force from to tracks"), ("ripple_delete", "clips linked ripple_tracks force from to tracks"), ("lift", "from to tracks linked force"), ("extract", "from to tracks linked ripple_tracks force"),
        ("move", "clips dt to dtrack mode linked ripple_tracks force from tracks"), ("copy", "clips linked from to tracks"), ("duplicate", "clips dt dtrack mode linked ripple_tracks from to tracks"), ("paste", "at mode dtrack linked ripple_tracks"), ("cut", "clips linked force from to tracks"),
        ("join", "clips"), ("enable", "clips linked from to tracks"), ("disable", "clips linked force from to tracks"), ("link", "clips"), ("unlink", "clips from to tracks linked"), ("rename", "clips name from to tracks linked"), ("label", "clips value from to tracks linked"), ("close_gap", "track at ripple_tracks"),
        ("close_all_gaps", "track ripple_tracks"), ("insert_gap", "at dur ripple_tracks"), ("swap", "clips linked"), ("freeze", "clips at dur ripple_tracks"), ("nudge", "clips dt dtrack mode linked ripple_tracks force from to tracks"),
        ("paste_attributes", "clips what keyframes from to tracks linked"), ("remove_attributes", "clips what keyframes from to tracks linked"), ("set", "clips role"), ("split_layers", "clip clips"),
        ("align_frame", "clips anchor reference at"), ("distribute_frame", "clips axis anchor reference at"), ("connect", "clips clip"),
    ]),
    ("trim", &[
        ("resize", "clip clips edge edits delta to overwrite linked"), ("ripple", "clip clips edge edits delta to linked ripple_tracks keep_sync"), ("roll", "clip clips edge edits delta to linked"), ("slip", "clip clips delta linked"),
        ("slide", "clip clips delta linked"), ("to_playhead", "clips edge at ripple linked ripple_tracks keep_sync"), ("extend", "clip clips edge edits to mode linked ripple_tracks keep_sync"), ("set_source", "clip clips in out linked ripple_tracks"),
        ("dynamic", "clip edge edits to delta rate seconds mode linked pass ripple_tracks keep_sync"),
    ]),
    ("track", &[("add", "kind name index"), ("remove", "track"), ("move", "track index"), ("set", "track values"), ("duplicate", "track tracks"), ("target", "track source"), ("folder", "track tracks folder name closed")]),
    ("marker", &[
        ("add", "at clip name note color dur keywords enabled role title thumbnail shapes character"), ("set", "id at name note color dur keywords enabled role title thumbnail character"), ("remove", "id"), ("list", "clip text color from to"), ("next", "at text color"), ("prev", "at text color"), ("chapters", "from to min"), ("annotate", "id shapes keep"),
    ]),
    ("speed", &[
        ("set", "clips clip speed reverse ripple keep_duration preserve_pitch linked ripple_tracks percent fps duration mode"), ("fit", "clips clip to"),
        ("ramp", "clips clip preset segments smooth jump linked ripple_tracks"), ("points", "clips clip points ripple dur linked ripple_tracks"),
        ("curve", "clips clip keys ripple dur linked ripple_tracks"), ("stretch", "clips clip at percent ripple linked ripple_tracks"), ("smooth", "clips clip at linked"), ("freeze", "clips clip at"),
        ("reset", "clips clip ripple linked ripple_tracks"), ("quality", "clips clip mode flow_range flow_quality"), ("beats", "clips clip strength linked"),
    ]),
    ("compound", &[("create", "clips name force"), ("decompose", "clip"), ("multicam", "media name offsets"), ("switch", "clip at angle cut"), ("split", "clips name")]),
    ("keyframe", &[
        ("add", "target param at value v vec interp ease handles preset"), ("remove", "target param at"), ("clear", "target param at"), ("list", "target param"), ("move", "target param at to"), ("ease", "target param at interp ease handles preset"), ("loop", "target param mode side"), ("smooth", "target param at path"), ("edit", "edits"), ("scale", "edits factor around"), ("reverse", "target param edits"), ("sheet", "target targets from to"), ("separate", "target param"), ("join", "target param"), ("auto", "on"), ("record", "target param points tolerance"), ("policy", "target mode"),
        ("expression", "target param expr at check remove"), ("modifier", "target param type params index remove file at check"), ("measure", "target"),
    ]),
    ("fx", &[
        ("add", "target clips type domain values index path follow overwrite password media"), ("remove", "fx fxs"), ("enable", "fx fxs"), ("disable", "fx fxs"), ("reorder", "fx index"), ("move", "fx fxs target clips index"), ("copy", "fx fxs target clips index"),
        ("reset", "fx fxs"), ("list", "target clips text type"), ("clear", "target clips"), ("pip", "clips values"), ("collage", "clips values"), ("measure", "fx fxs target clips"), ("sample", "fx fxs at points"), ("stamp", "fx at points radius erase"), ("dead_pixels", "fx"), ("repair", "target at to by erase"), ("graphic", "fx source"),
        ("install", "path follow overwrite password"), ("uninstall", "type"), ("review", "type hash follow password text"), ("seal", "path to password"), ("new", "to kind name"),
    ]),
    ("audio_measure", &[("loudness", "target from to history"), ("clips", "clips"), ("spectrum", "target from to size"), ("spectrogram", "target from to width height"), ("phase", "target from to width"), ("silence", "target from to threshold min_silence"), ("picture", "target from to width height"), ("excerpt", "target from to channels rate"), ("state", "")]),
    ("audio_process", &[
        ("normalize", "clips target mode level max_true_peak relative from to"), ("remove_silence", "clips threshold min_silence pad action ripple_tracks"), ("bounce", "clips target from to"),
        ("type_preset", "clips type clean level"), ("auto_mix", "from to level music duck"), ("fit_music", "clips dur way"), ("beats", "clips every mark"), ("key", "clips apply"), ("learn_noise", "fx from to"), ("renew", "ids"), ("checkerboard", "clips by crossfade"), ("match", "clips ref kinds amount amounts"), ("zero_crossing", "clips edge within"), ("repair_samples", "clips from to samples channels"), ("field_mix", "path as order from to overwrite"), ("separate", "clips"), ("tts", "text voice speed pitch clip at track"), ("convert", "clips voice"), ("voices", ""), ("consent", "who agreed when for voice"), ("consent_remove", "id"),
    ]),
    ("audio_automation", &[
        ("list", "target"), ("mode", "target targets mode follow_edits"), ("write", "target param mode points held"), ("draw", "target param from to v0 v1 shape period"), ("clear", "target param from to"),
        ("follow", "target object width from to"),
    ]),
    ("audio_bus", &[
        ("list", ""), ("add", "name source sources how level format"), ("remove", "bus"), ("set", "bus group values"), ("move", "bus index"), ("route", "source sources to channels"),
        ("send", "source sources to level pan pre on"), ("send_remove", "source sources to"), ("group", "source sources name group"), ("group_remove", "group"),
        ("coalesce", "group"), ("link", "source sources link params name on"), ("unlink", "link source sources"), ("objects", "path media from to overwrite layout"),
    ]),
    ("comp", &[
        ("kinds", "category kind"), ("list", ""), ("get", "comp clip fx"), ("create", "clips name bin force"), ("effect", "clip clips comp name"), ("unique", "clip fx"), ("reset", "comp clip fx"), ("delete", "comp clip fx"),
        ("add", "comp clip fx kind after to port group media source values pos script path"), ("write", "comp clip fx node at overwrite"), ("remove", "comp clip fx nodes node"), ("connect", "comp clip fx from to port out"),
        ("disconnect", "comp clip fx to port"), ("insert", "comp clip fx node to port"), ("set", "comp clip fx node values"), ("move", "comp clip fx positions"),
        ("group", "comp clip fx nodes node name"), ("ungroup", "comp clip fx node"), ("publish", "comp clip fx node param name"), ("unpublish", "comp clip fx id group"),
        ("copy", "comp clip fx nodes node"), ("paste", "comp clip fx group pos"), ("duplicate", "comp clip fx nodes node group pos"),
        ("shape_add", "comp clip fx node shape points smooth open op_with invert opacity feather name enabled pressure"),
        ("shape_set", "comp clip fx node shape points smooth key at interp op_with invert opacity feather name enabled"), ("shape_remove", "comp clip fx node shape"),
        ("curve", "comp clip fx node curve points"), ("macro_save", "comp clip fx node name path overwrite"), ("macro_list", ""), ("macro_add", "comp clip fx name path group pos"),
        ("publish_set", "comp clip fx id group name page range place"), ("annotate", "comp clip fx group note text rect color mark remove"), ("instance", "comp clip fx node pos"), ("independent", "comp clip fx nodes node"),
        ("version_add", "comp clip fx node name"), ("version_choose", "comp clip fx node number"), ("version_remove", "comp clip fx node number"), ("cache", "comp clip fx nodes node on"), ("check", "code"),
        ("script_save", "comp clip fx node name overwrite"), ("script_list", ""), ("passes", "comp clip fx media group"), ("crypto", "comp clip fx node at"), ("pick", "comp clip fx node at at_xy names add"), ("calibrate", "comp clip fx node lines"), ("template_save", "comp clip fx kind name path overwrite dur intro outro"), ("import_3d", "comp clip fx path group values pos"), ("export_camera", "comp clip fx node path overwrite at dur"), ("variants", "comp clip fx node set choice prim"), ("export_3d", "comp clip fx node path overwrite at dur"), ("review", "comp clip fx node values"),
    ]),
    ("link", &[("help", ""), ("list", "target at"), ("check", "target expression at"), ("set", "target expression at"), ("remove", "target bake at")]),
    ("generator", &[("list", ""), ("add", "type at dur track clip values points smooth open"), ("flight", "clips units show words"), ("spectrum", "target from to clip values"), ("chapters", "from to edge names")]),
    ("assemble", &[
        ("shots", "ids"), ("music", "ids music"), ("montage", "ids photos album music secs seed pace order shortest longest from size rate must title dissolve flawed repeat nat reframe name images"),
        ("rough_cut", "ids photos music secs seed size rate brief lines titles cover nat reframe name images"), ("highlights", "ids secs shortest longest size rate words flawed repeat nat reframe name images"),
        ("script", "text voice speed style music ids size rate seed name captions"), ("plan", "plan cut"), ("apply", "plan swap name reframe images"), ("judge", "music limits render"),
    ]),
    ("collab", &[("list", ""), ("changes", "since mine"), ("follow", "after kinds wait mine"), ("lease", "objects seconds note"), ("release", "lease"), ("share", "name"), ("unshare", ""), ("lock", "objects"), ("unlock", "objects"), ("refresh", "prefer resolve discard"), ("say", "note"), ("join", "name"), ("leave", ""), ("cloud", "step bytes copy prefer resolve")]),
    ("assistants", &[("list", ""), ("show", "id"), ("connect", "id agreed"), ("disconnect", "id agreed"), ("test", "id")]),
    ("chat", &[("state", ""), ("send", "text about place"), ("stop", ""), ("new", ""), ("open", "id"), ("forget", "id"), ("undo", "turn"), ("agree", ""), ("pay", ""), ("dismiss", ""), ("choose", "path"), ("model", "model effort"), ("unqueue", "message"), ("reorder", "message place"), ("now", "message"), ("go_on", "")]),
    ("diagnostics", &[("list", ""), ("get", "report section bundle"), ("save", "path sections bundle overwrite")]),
    ("privacy", &[("find", "clips kinds step images"), ("apply", "review exclude only style strength margin"), ("check", "clips kinds step images review exclude"), ("list", "clips"), ("remove", "clips")]),
    ("qc", &[("visual", "from to clips since_rev images limits"), ("scan", "from to path media rules limits"), ("flash", "from to path media suggest"), ("verify", "path job from to checksum limits"), ("pace", "long short from to"), ("spelling", "clips languages guesses limit profile")]),
    ("recipe", &[
        ("list", ""), ("get", "id"), ("check", "recipe"), ("run", "id params hash"), ("start", "id params hash"), ("next", "run"), ("stop", "run"), ("save", "recipe to overwrite"), ("from_log", "from until id name"),
        ("review", "id note hash"), ("import", "path to overwrite"), ("export", "id path overwrite"), ("remove", "id"), ("tasks", "suite task"), ("eval", "suite task"), ("setup", "task"), ("score", "task"),
    ]),
    ("variant", &[
        ("create", "shape size secs language name reframe"), ("list", ""), ("update", ""), ("detach", ""), ("render", "folder preset settings master start"),
        ("shorts", "count shortest longest words shape size parts captions"),
    ]),
    ("cover", &[("find", "count from to mark name"), ("make", "at text small shape style place name open")]),
    ("transcribe", &[("create", "ids clips language stream hints again instead"), ("speakers", "ids clips count stream")]),
    ("transcript", &[
        ("languages", ""), ("get", "ids id from to words detail stream speaker name"), ("set", "id words text stream"), ("import", "id path items language stream corrected"), ("export", "path id ids stream from to words speaker name detail overwrite"), ("remove", "ids id stream"),
        ("search", "query ids fuzzy in mark speaker name"), ("speaker", "id speaker name color into words stream"), ("delete", "words text all close ripple_tracks"), ("move", "words before ripple_tracks"),
        ("place", "id words from to stream mode at handles ripple_tracks"), ("fillers", "clips phrases repeats more action ripple_tracks"), ("pauses", "clips longest keep action ripple_tracks"),
        ("assemble", "spans text path handles name"), ("allow", ""), ("align_script", "script text format ids alternates name handles"),
    ]),
    ("audio_monitor", &[
        ("state", ""), ("set", "mode dim mute level reference at_reference source binaural follow_head head"), ("signal", "signal dbfs hz every to"), ("speakers", ""), ("speakers_save", "name device channels trim delay overwrite"),
        ("speakers_use", "name"), ("speakers_remove", "name"),
    ]),
    ("audio_record", &[
        ("state", ""), ("devices", ""), ("allow", ""), ("arm", "track tracks inputs"), ("start", "track tracks inputs loop passes at until preroll count beat device monitor name marker"), ("stop", ""), ("cancel", ""), ("takes", "track clip"), ("use", "clip media"), ("layers", "track"), ("layer", "track of name"), ("audition", "track layer"), ("promote", "layer from to crossfade"),
        ("script", "text"), ("prompt", "at"), ("cues", "character"), ("cues_from", "track"),
        ("pads", ""), ("pad", "media note group remove"), ("foley", "on track device"), ("hit", "note velocity"),
    ]),
    ("audio_units", &[("list", "text"), ("look", "id again"), ("presets", "id"), ("preset", "fx number"), ("state", "fx"), ("window", "fx show"), ("keep", "fx state"), ("scan", "again"), ("notes", "fx score")]),
    ("model", &[("list", ""), ("check", "id"), ("install", "path overwrite"), ("use", "id"), ("remove", "id"), ("write", "id path overwrite"), ("providers", "id"), ("provider_add", "path"), ("provider_allow", "id hash"), ("provider_key", "id key"), ("provider_remove", "id"), ("generate", "kind prompt provider dur size seed cost clip edge at track")]),
    ("openfx", &[("list", "text"), ("look", "id bundle again"), ("folders", "folders"), ("allow", "id"), ("block", "id why"), ("state", "fx"), ("overlay", "fx pixel"), ("pen", "fx phase xy pixel"), ("press", "fx param")]),
    ("sound_library", &[
        ("state", ""), ("index", "paths"), ("search", "text shorter longer channels favourite folder limit"), ("tag", "path paths add remove favourite"), ("forget", "path"), ("audition", "path sound from"),
        ("stop", ""), ("add", "path sound at track sync mode volume from"), ("accent", "on volume"), ("compose", "style secs at seed bpm volume place"),
    ]),
    ("color_manage", &[
        ("get", ""), ("set", "values"), ("spaces", ""), ("register", "def"), ("unregister", "space"), ("adopt", "space"), ("keep", "space"), ("input", "ids clips space range exposure lut alike"), ("input_lut", "ids clips lut lut_input lut_output lut_mix mode look look_mix"),
        ("rule_set", "match mode lut lut_input lut_output lut_mix look look_mix"), ("rule_remove", "match"), ("cameras", ""), ("ocio", "config display view looks text"), ("trim", "target values clips whole show remove"), ("hdr10plus", "path media to overwrite analyze"), ("hdrvivid", "path media to overwrite analyze"), ("dolby", "path to overwrite remove analyze"),
    ]),
    ("lut", &[
        ("list", "text clip"), ("apply", "clips lut mix node targets stage lut_input"), ("look", "clips lut mix"), ("clear", "clips"), ("import", "paths"), ("remove", "paths"), ("restore", "paths"), ("info", "lut"),
        ("export", "clip path size space shaper overwrite"), ("convert", "lut path overwrite"), ("missing", ""), ("relink", "path lut"), ("preview", "clip clips lut mix node stage lut_input at width format"),
    ]),
    ("grade", &[
        ("get", "clips clip"), ("set_curve", "clip clips node targets curve points at"), ("copy", "clip"), ("apply", "from clips clip"), ("reset", "clips clip node"), ("enable", "clips clip"), ("disable", "clips clip"),
        ("look", "clips clip node lut look mix look_mix"), ("cdl_set", "clip clips slope offset power sat"), ("cdl_export", "clips path overwrite"), ("cdl_import", "path clips clip"), ("amf_export", "clip path overwrite"), ("amf_import", "path clips clip project"), ("auto", "clips clip strength"),
        ("warp", "clip node targets points plane range mode xy at"), ("pick", "clip node targets xy patch points at mode"), ("ripple", "from node clips group mode"), ("pick_white", "clip node xy at keep"), ("pick_grey", "clip node xy at"), ("pick_black", "clip node xy at keep"),
        ("match", "clips clip reference at strength method space"), ("chart", "clip chart at quad patches columns white display"), ("pipeline", "clips clip node mode lut lut_input lut_output look look_mix"), ("save", "clip name album memory at"), ("load", "path memory clips clip"), ("saved", ""), ("saved_remove", "path"), ("trace", "from_seq to_seq rules clips choose"), ("before_after", "clips before words"),
    ]),
    ("grade_node", &[
        ("add", "clip node after before kind connect fx pos media channel offset invert graph"), ("remove", "clip node nodes"), ("connect", "clip node from to input key graph"), ("disconnect", "clip node to input key graph"), ("insert", "clip node from to input graph"),
        ("extract", "clip node nodes"), ("swap", "clip nodes"), ("set", "clip node values"), ("move", "clip node positions"), ("copy", "clip node nodes windows"), ("paste", "clip node after still path graph"), ("duplicate", "clip node nodes positions graph"),
        ("copy_to", "from targets params keyframes"), ("swap_channels", "node targets clip channels"), ("window_add", "clip node shape values points invert combine name enabled"), ("window_set", "clip window values points invert combine name enabled index at"), ("window_remove", "clip window"),
        ("window_duplicate", "clip window node"), ("window_convert", "clip window at"),
        ("share", "clip node nodes clips name shared"), ("unlink", "clip node nodes"), ("lock", "clip node nodes on"), ("rename", "clip node name"), ("uses", "clip node shared"),
        ("presets", ""), ("preset_save", "clip node name params overwrite"), ("preset_apply", "clip node targets name"), ("preset_remove", "name"), ("matte", "clip node media channel offset invert"), ("alpha_out", "clip node on"), ("compound", "clip node nodes"), ("decompose", "clip node"), ("layer", "clip node index graph"),
    ]),
    ("grade_version", &[
        ("add", "clips clip name"), ("list", "clip clips"), ("select", "clips clip index step shared"), ("remove", "clip clips index shared"), ("rename", "clip clips index name shared"), ("move", "clip clips index to"), ("share", "clips clip name"), ("unshare", "clips clip"), ("default", "clip clips shared"),
    ]),
    ("grade_group", &[("add", "clips group name"), ("remove", "clips"), ("list", ""), ("rename", "group name"), ("grade", "group side"), ("split", "clips group name"), ("collapse", "clips group")]),
    ("still", &[("grab", "clip at name album"), ("list", ""), ("apply", "id clips"), ("remove", "id"), ("set", "id name album")]),
    ("frame_get", &[
        ("frame", "at clip clips width format bypass_grades raw key stats cols scopes crop space overlays node channel"), ("grid", "at clip clips width format bypass_grades raw key stats cols scopes"), ("before_after", "at clip clips node width format stats cols scopes"),
        ("contact_sheet", "count from to width format bypass_grades raw key stats cols scopes every clip ids"), ("media", "ids at width format raw cols scopes"),
        ("clip", "clip from to ids as max_tokens fps max_bytes width embed"), ("pixel", "at clip ids xy radius raw bypass_grades"),
    ]),
    ("frame_sheet", &[
        ("compare", "clip clips ids at with reference layout width format bypass_grades raw key stats cols scopes"), ("lightbox", "filter frame order offset width format bypass_grades raw key stats cols scopes"),
    ]),
    ("frame_save", &[
        ("frame", "path overwrite at clip clips bypass_grades raw key width crop space overlays node channel"), ("grid", "path overwrite at clip clips width bypass_grades raw key cols scopes language"), ("before_after", "path overwrite at clip clips node width cols scopes language"),
        ("compare", "path overwrite clip clips ids at with reference layout width bypass_grades raw key cols scopes language"), ("lightbox", "path overwrite filter frame order offset width bypass_grades raw key cols scopes language"),
        ("contact_sheet", "path overwrite count from to width bypass_grades raw key cols scopes every clip ids language"), ("media", "path overwrite ids at width cols scopes language")
    ]),
    ("render", &[
        ("add", "path preset settings values from to name start overwrite keep_both force photos"), ("patch", "path picture settings from to name start overwrite force"), ("set", "job preset values name enabled from to photos"), ("start", "job jobs overwrite keep_both force hash"), ("pause", "job"), ("resume", "job"),
        ("cancel", "job"), ("remove", "job jobs"), ("move", "job index"), ("duplicate", "job"), ("check", "job deep"), ("presets", ""), ("validate", "path preset settings values overwrite from to"), ("clear", ""), ("live", "path at dur overwrite"),
    ]),
    ("job", &[("list", ""), ("get", "job"), ("wait", "job timeout"), ("log", "job")]),
    ("cache", &[
        ("status", ""), ("set", "mode scale format days on_battery folder"), ("render", "from to clips of timeout"), ("mark", "from to clips of"), ("unmark", "from to clips of"), ("keep", "of timeout"), ("let_go", "of"), ("measure", "from to clips of"),
        ("verify", "from to clips of samples"), ("list", ""), ("clear", "what from to clips of project days"),
    ]),
    ("tasks", &[("list", ""), ("pause", "id all"), ("resume", "id all"), ("cancel", "id")]),
    ("render_in_place", &[("start", "clips codec handles to"), ("status", ""), ("revert", "clips")]),
    ("media_sync", &[
        ("find", "ids method reference max_offset offsets distances least marker"), ("attach", "ids sounds method reference max_offset offsets distances least mode marker"), ("nudge", "ids sounds by"), ("detach", "ids sounds"),
        ("list", "ids"), ("align", "clips reference method max_offset least mode marker"), ("angles", "at"),
    ]),
    ("multicam", &[
        ("create", "media angles method offsets distances reference max_offset least marker names name sound sound_angle place bin"), ("auto_group", "media by min names sound"), ("info", "clip multicam"),
        ("set", "clip multicam angle name enabled shift to"), ("add_angle", "clip multicam media method offsets distances max_offset least marker name names"), ("remove_angle", "clip multicam angle"),
        ("resync", "clip multicam method reference max_offset least marker"), ("switch", "clip at angle cuts av cut pass"), ("auto_switch", "clip rules from to"), ("audio", "clip clips multicam mode sound angle"),
        ("grade", "clip clips per"), ("flatten", "clip clips"), ("join", "clip clips"), ("split_gaps", "clip multicam gap"), ("from_timeline", "clip name"), ("originals", "clip multicam paths shift"),
        ("use_originals", "clip multicam on"),
    ]),
    ("take", &[
        ("add", "clip clips media in out sound"), ("select", "clip clips take length ripple_tracks"), ("next", "clip clips length ripple_tracks"), ("previous", "clip clips length ripple_tracks"),
        ("rate", "clip clips take rating note"), ("remove", "clip clips take"), ("finalise", "clip clips"), ("list", "clip clips"),
    ]),
    ("crop", &[("set", "clips left right top bottom soft stays at"), ("aspect", "clips ratio x y at"), ("reset", "clips"), ("get", "clips at")]),
    ("duration", &[("set", "clips length by keep ripple at_most linked ripple_tracks"), ("get", "clips")]),
    ("fade", &[("set", "clips in out curve curve_in curve_out linked"), ("batch", "clips in out crossfade curve curve_in curve_out linked"), ("to_playhead", "clips edge at linked"), ("clear", "clips edge linked"), ("get", "clips linked")]),
    ("flag", &[("add", "clips ids colors"), ("remove", "clips ids colors"), ("set", "clips ids colors"), ("clear", "clips ids"), ("list", "")]),
    ("gap", &[
        ("list", "tracks from to longer shorter"), ("trim", "gaps edge delta ripple linked ripple_tracks"), ("set", "gaps length ripple_tracks"), ("close", "gaps ripple_tracks"), ("fill", "gaps source how"),
        ("copy", "gaps"), ("cut", "gaps ripple_tracks"), ("paste", "at tracks ripple_tracks"),
    ]),
    ("match_frame", &[("source", "at clip track show"), ("timeline", "media source_at show limit"), ("elsewhere", "at clip track show limit"), ("uses", "media clip limit")]),
    ("media_table", &[("columns", ""), ("rows", "columns text bin ids sort limit offset"), ("set", "cells"), ("export", "path columns text bin ids sort overwrite"), ("import", "path match columns"), ("fields", ""), ("define", "name kind choices"), ("undefine", "name")]),
    ("nudge", &[("clips", "clips by steps step linked"), ("cuts", "cuts by steps step how linked ripple_tracks"), ("sound", "clips by steps step how"), ("frames", "clips")]),
    ("pan_zoom", &[("set", "clips start end preset amount ease lock"), ("swap", "clips"), ("clear", "clips"), ("get", "clips"), ("punch", "clips amount split longest"), ("beats", "clips kind strength"), ("depth", "clips preset amount")]),
    ("playback", &[
        ("range", "from to loop speed"), ("around", "at pre post loop speed"), ("again", ""), ("loop", "on"), ("bypass", "grades effects compositions"), ("scrub", "on"), ("stop", "back"), ("state", ""), ("get", ""), ("set", "decode"), ("check", "seconds"), ("checked", ""), ("draw_again", ""),
    ]),
    ("replace", &[("clip", "clip source align at source_at keep"), ("media", "media with keep")]),
    ("still_export", &[
        ("markers", "folder color from to name format size quality overwrite bypass_grades"), ("clips", "folder clips which name format size quality overwrite bypass_grades"),
        ("times", "folder at name format size quality overwrite bypass_grades"), ("plan", "as folder color from to clips which at name format"),
    ]),
    ("media_text", &[("list", "id"), ("cues", "id stream limit"), ("subtitles", "id stream clip offset"), ("markers", "id clip offset")]),
    ("render_preset", &[
        ("list", ""), ("get", "id"), ("save", "name job values icon note replace only"), ("update", "id job values name icon note"), ("remove", "id"), ("restore", "id"), ("export", "id ids path folder overwrite"), ("import", "path"),
        ("apply", "id job"),
    ]),
    ("vfx", &[("name", "clips pattern start step again"), ("pull", "clips handles slate name folder settings overwrite"), ("return", "clips paths dry"), ("list", "clips")]),
    ("conform", &[("report", "which require bin path overwrite limit"), ("run", "which require bin"), ("link", "clip media by"), ("edl", "kind path overwrite"), ("lock", "clips on"), ("conflicts", "clips bin require prefer"), ("resolve", "clips bin require prefer media by"), ("reconform", "clips bin folder require by"), ("compare", "path media from to offset limit_unlike space")]),
    ("help", &[("topics", ""), ("get", "id language"), ("search", "text language"), ("write", "path overwrite language")]),
    ("keywords", &[
        ("list", ""), ("suggest", "text"), ("add", "names"), ("remove", "names"), ("favourite", "names on"), ("rename", "name to"), ("apply", "ids names off"), ("rate", "ids rating good"),
    ]),
    ("device", &[
        ("list", ""), ("state", ""), ("midi_map", "device control param command args mode min max step profile page learn seconds"), ("hid_map", "device control param command args mode min max step profile page learn seconds"),
        ("osc_map", "control param command args mode min max step profile page learn seconds"), ("panel_map", "device"), ("unmap", "control profile"), ("learn", "stop"), ("protocol", "device protocol"), ("page", "profile page"), ("remove", "profile"),
        ("export", "profile path overwrite"), ("import", "path"), ("discover", "seconds"), ("timecode", "mode source device channel offset freewheel"),
        ("allow", "device"), ("refuse", "device"), ("remote_monitor", "action height network"), ("stream_out", "kind action name height network"), ("console", "device"),
        ("calibrate", "action name set surface area patch xyz yxy readings points nits folder path language overwrite"), ("video_out", "id format levels action"),
    ]),
    ("hook", &[("list", ""), ("set", "name on kind all_jobs path args url sound timeout retries"), ("remove", "name"), ("review", "name hash"), ("test", "name"), ("stop", "name"), ("log", "")]),
    ("script", &[
        ("run", "lang code name args timeout"), ("list", ""), ("get", "name"), ("save", "name lang code note overwrite"), ("remove", "name"), ("review", "lang code name args"), ("stop", "run"), ("client", "lang path overwrite"),
        ("examples", ""), ("intents", ""), ("intent", "name args"), ("panel_install", "path overwrite hash"), ("panels", ""), ("panel_remove", "name"),
    ]),
    ("deliver", &[
        ("credentials", "path job"), ("kdm", "path cert window to signer overwrite"), ("upload", "job path service title text"), ("nodes", "folder"), ("node_add", "folder on allow"), ("dispatch", "job folder"),
        ("recall", "id folder"), ("retry", "id folder"),
    ]),
    ("remote", &[("state", ""), ("approve", "code scopes"), ("refuse", "request"), ("forget", "device")]),
    ("capture", &[("state", ""), ("devices", ""), ("allow", "what"), ("record", "sources to at rate codec name format timecode"), ("stop", ""), ("cancel", ""), ("live_grade", "action source on device path overwrite"), ("tether", "action source folder album new_album name preset setting value steps on"), ("cards", "action id"), ("deck", "action source timecode"), ("batch", "action source list path preroll handles codec"), ("tape_out", ""), ("mark", "multicam clip at back name"), ("replay", "multicam clip marks angles before after speed stinger transition name"), ("scan", "clips steady sound track advance")]),
    ("macro", &[
        ("record", ""), ("stop", "name note"), ("cancel", ""), ("state", ""), ("list", ""), ("get", "name"), ("set", "name steps params note"), ("run", "name values hash"), ("rename", "name to"), ("remove", "name"),
        ("export", "name path overwrite"), ("import", "path name"),
    ]),
    ("media_location", &[("get", ""), ("set", "values"), ("map", "from to"), ("unmap", "from"), ("check", ""), ("apply", "")]),
    ("media_manage", &[
        ("plan", "ids timelines handles"), ("copy", "ids timelines to handles sidecars"), ("move", "ids timelines to handles sidecars"), ("transcode", "ids timelines to handles codec"), ("extract_audio", "ids to depth"),
        ("clone", "paths to also name verify report overwrite"), ("verify", "path"),
        ("ingest", "preset paths to also name verify bin report overwrite"), ("ingest_presets", ""), ("ingest_save", "name values overwrite"), ("ingest_remove", "name"), ("ingest_restore", "name"), ("status", ""),
    ]),
    ("media_subclip", &[("create", "id clip in out from to name bin"), ("set", "id ids in out"), ("lift", "id ids")]),
    ("media_usage", &[("list", "ids limit"), ("unused", "limit"), ("duplicates", "limit"), ("remove", "what ids"), ("unite", "ids")]),
    ("project_check", &[("report", "path"), ("repair", "kinds")]),
    ("project_manager", &[
        ("list", "library text sort removed limit"), ("info", "path"), ("picture", "path frame width"), ("rename", "path name"), ("duplicate", "path name"), ("move", "path to"), ("copy", "path to"), ("folder", "to name"), ("trash", "path"),
        ("restore", "path"), ("library_add", "path name"), ("library_list", ""), ("library_remove", "name library"), ("library_check", "library"), ("library_backup", "library to"), ("library_restore", "path to"),
    ]),
    ("project_package", &[
        ("contents", "path"), ("write", "path media timelines used_only sidecars luts stills caches keep_private verify overwrite"),
        ("archive", "path media timelines used_only handles sidecars luts stills caches keep_private verify"), ("verify", "path"), ("restore", "path to search open discard anyway"), ("merge", "path"),
        ("handoff", "path timelines used_only sidecars luts stills caches keep_private verify overwrite"), ("return", "path"),
    ]),
    ("project_template", &[
        ("save", "name clips note"), ("list", ""), ("new", "template name path overwrite discard"), ("remove", "template name"), ("export", "template path overwrite"), ("import", "path name clips"),
        ("preset_save", "name overwrite"), ("preset_list", ""), ("preset_apply", "name"), ("preset_default", "name"), ("preset_remove", "name"), ("preset_export", "name path overwrite"), ("preset_import", "path name"),
    ]),
    ("report", &[("lists", ""), ("write", "list path stills columns language paths encoding overwrite music_tracks text only gaps tracks color from to sort what")]),
    ("review", &[
        ("add", "at text author dur shapes"), ("reply", "id text author"), ("resolve", "id on author"), ("set", "id text at dur shapes"), ("remove", "id"), ("list", "status author text"), ("export", "path overwrite"),
        ("import", "path password"), ("to_markers", "ids"), ("from_markers", "color author"), ("publish", "path movie embed height title about language overwrite password"), ("collect", "path password"), ("sync", "folder movie markers service title about"),
    ]),
    ("bin_file", &[("export", "bin path overwrite"), ("import", "path parent"), ("contents", "path")]),
    ("shared_bin", &[("list", "bin text"), ("create", "bin"), ("add", "bin ids keys"), ("use", "bin items"), ("remove", "bin items"), ("delete", "bin")]),
    ("diff", &[("compare", "a b as"), ("apply", "patch to")]),
    ("snapshot", &[("add", "name note"), ("list", ""), ("restore", "id"), ("branch", "id path overwrite"), ("compare", "id with"), ("set", "id name note"), ("remove", "id")]),
    ("timeline_backup", &[("keep", ""), ("list", ""), ("restore", "path")]),
    ("timeline_index", &[
        ("events", "text only gaps tracks from to sort offset limit columns"), ("markers", "text color from to offset limit"), ("find", "text what offset limit"),
    ]),
    ("variables", &[
        ("list", "clip"), ("expand", "template clips ids start"), ("set", "name value"), ("rename", "template clips ids start"), ("titles", "template clips start"), ("fields", "ids values"),
    ]),
    ("timeline_build", &[
        ("media", "media bin text order descending gap handles trim_ends transition transition_length name rate size video audio activate"), ("handles", "handles gap tracks name activate"),
    ]),
    ("interchange", &[
        ("formats", ""), ("import", "path kind name search rate offset encoding timed_for extract originals of"), ("export", "path format version track from to offset encoding plain_text drop_frame language timed_for overwrite paths embed handles reference notes depth"),
    ]),
    ("library", &[
        ("list", "kind text"), ("save", "name from edge type values kind section"), ("apply", "keys clips"), ("set", "keys name mix values"), ("reset", "keys"), ("order", "keys"), ("duplicate", "keys folder name"), ("remove", "keys"), ("restore", "keys"),
        ("export", "keys path overwrite"), ("import", "path defaults"), ("default", "keys"),
    ]),
    ("subtitle", &[
        ("add", "text at dur track"), ("add_many", "items track"), ("set", "clips clip text start end"), ("list", "track query"), ("import_srt", "path offset track encoding"),
        ("export_srt", "path track overwrite"), ("style", "values track preset region"), ("clear", "track"), ("from_speech", "language from to clips track rules values speakers replace"),
        ("split", "clips clip at index rules"), ("merge", "clips rules"), ("shift", "clips clip track by ripple"), ("snap", "clips clip track to within"), ("words", "clips clip track"),
        ("clip_style", "clips clip values region reset"), ("pair", "track with texts language"), ("translate", "track clips clip language texts glossary provider"), ("dub", "track voice fastest duck"), ("unpair", "track"), ("link", "clips clip track"), ("unlink", "clips clip track"), ("convert", "clips clip track into"), ("check", "track rules profanity"), ("fix", "track rules profanity mask"), ("spell", "track clips clip language known"),
        ("export", "path tracks track merged overwrite speakers"), ("language", "track language"), ("replace", "find with regex case whole clips track"),
    ]),
    ("title", &[("add", "text preset type at dur track values runs template fields actions"), ("set", "clips text values runs preset fields actions"), ("presets", "category"), ("fonts", "query cjk"),
        ("get", "clips"), ("style", "clips values reset find nth regex case whole chars line word"), ("ruby", "clips kind find nth regex case whole chars line word"),
        ("replace", "find with regex case whole clips track"), ("check", "clips"), ("fit", "clips lines width"), ("animations", ""),
        ("watermark", "text media position size opacity margin from to remove"), ("burnin", "values preset reset clips"), ("template_save", "clip clips name path overwrite intro outro"), ("template_apply", "name path version at dur track values media"),
        ("template_list", ""), ("template_update", "clips version"), ("template_import", "path name"),
        ("from_csv", "path mapping preset template values at dur gap track rows key encoding"), ("from_clips", "clips mapping preset template values dur track"), ("data", "clips path encoding"), ("data_update", "clips path encoding"), ("data_release", "clips"), ("slots", "clips"), ("override", "clips values"), ("font_set", "fonts favourite allowed"), ("words", "words remove"), ("introduce", "text at clip dur sound"), ("behind", "text clip at dur values"),
    ]),
    ("transition", &[
        ("set", "clips edits edge type dur align values handles template media"), ("add", "clips edits type dur align values handles track from until template media"), ("toggle", "clips edits edge to type dur align values handles"),
        ("replace", "clips edits edge track everywhere with_type type dur align values handles"), ("copy", "from clips edits edge handles"), ("remove", "clips edits edge"), ("find", "type track from until"),
        ("check", "clips edits edge smooth"), ("default", "type dur align values sound reset"), ("preset_save", "from name overwrite"), ("preset_apply", "preset clips edits edge dur align values handles"),
        ("list", "text type"),
        ("add_all", "clips edits track from until type dur align values handles"),
    ]),
];
/// Operations of which nobody has read yet what they use, by tool ("" = all of the tool), and whose branch they are from: they take every argument of their tool. This list only gets
/// shorter: a new operation has a row.
pub(crate) const UNREAD: &[(&str, &str, &str)] = &[
];
pub fn unread(tool: &str, op: &str) -> bool {
    UNREAD.iter().any(|u| u.0 == tool && (u.1.is_empty() || u.1.split(' ').any(|o| o == op)))
}
pub(crate) fn row(tool: &str, op: &str) -> Option<&'static str> {
    USES.iter().find(|t| t.0 == tool)?.1.iter().find(|o| o.0 == op).map(|o| o.1)
}
pub(crate) fn takes(tool: &str, op: &str, arg: &str) -> bool {
    ALL.contains(&arg) || row(tool, op).is_none_or(|r| r.split(' ').any(|x| x == arg))
}
/// The operations of a tool that use an argument.
pub(crate) fn takers(tool: &str, arg: &str) -> Vec<&'static str> {
    USES.iter().find(|t| t.0 == tool).map_or(vec![], |t| t.1.iter().filter(|o| o.1.split(' ').any(|x| x == arg)).map(|o| o.0).collect())
}
/// What an operation of the tool does not use, in a call as it came: said before what is wrong with its value.
pub(crate) fn stray(t: &ToolDef, v: &Value) -> Result<()> {
    let (Some(m), op) = (v.as_object(), v["op"].as_str().unwrap_or("")) else { return Ok(()) };
    let props = t.input_schema();
    let known = m.iter().filter(|(k, v)| !v.is_null() && props["properties"].get(k.as_str()).is_some()).map(|x| x.0);
    let r = if t.ops.contains(&op) { stray_keys(t, op, known) } else { Ok(()) };
    // (no argument of its own either: said with the others)
    let dry = t.read_only && m.contains_key("dry_run") && props["properties"].get("dry_run").is_none();
    r.map_err(|e| if dry { anyhow!("{e:#}. It has no dry_run: it only looks") } else { e })
}
fn stray_keys<'a>(t: &ToolDef, op: &str, keys: impl Iterator<Item = &'a String>) -> Result<()> {
    let what = if op.is_empty() { t.name.to_string() } else { format!("{} op={op}", t.name) };
    let stray: Vec<String> = keys
        .filter(|k| !takes(t.name, op, k))
        .map(|k| {
            let by: Vec<_> = takers(t.name, k).into_iter().filter(|o| doors::held_call(t.name, o).is_none()).collect();
            if by.is_empty() {
                return k.to_string();
            }
            let hint = if t.name == "grade" && k == "node" { "; grade_node op=set with values {enabled: …} switches one node, param_set on node:<clip>/<node> sets its values" } else { "" };
            format!("{k} (it is for {}{hint})", by.iter().map(|o| format!("op={o}")).collect::<Vec<_>>().join(", "))
        })
        .collect();
    if !stray.is_empty() {
        let own: Vec<&str> = row(t.name, op).unwrap_or("").split(' ').filter(|x| !x.is_empty()).collect();
        let own = if own.is_empty() { "no other arguments".into() } else { own.join(", ") };
        bail!("{what} does not take {}. It takes {own}; nothing was done", stray.join("; "))
    }
    Ok(())
}
/// Refuses what the operation does not use, and what cannot be meant together. Nothing was done yet.
pub(crate) fn check(t: &ToolDef, a: &Args) -> Result<()> {
    let op = a.op();
    let what = if op.is_empty() { t.name.to_string() } else { format!("{} op={op}", t.name) };
    stray_keys(t, op, a.map().keys())?;
    let has = |k: &str| a.get(k).is_some();
    if matches!((t.name, op), ("comp", "shape_add" | "shape_set") | ("mask", "add" | "set")) {
        tools::comp::points(a, false).context("points")?;
    }
    let why = match (t.name, op) {
        ("edit", "split") if has("clips") && has("tracks") => "takes clips or tracks, not both: clips are split wherever they are",
        ("edit", "move") if has("dt") && has("to") && !has("from") => "takes dt or to, not both",
        ("edit", "duplicate") if !has("dt") => "needs dt: how far from the original the copy goes (dt=0 with dtrack: above or below it). Without it the copy would lie on what comes next",
        ("trim", "resize" | "ripple" | "roll") if has("delta") && has("to") => "takes delta or to, not both",
        ("trim", "resize" | "ripple" | "roll" | "slip" | "slide" | "extend" | "set_source") if has("clip") && has("clips") => "takes one clip: clip or clips, not both",
        ("trim", "resize" | "ripple" | "roll" | "extend" | "dynamic") if has("edits") && ["clip", "clips", "edge"].iter().any(|k| has(k)) => "takes one edit (clip and edge) or edits, not both",
        ("trim", "to_playhead") if a.bool("keep_sync") == Some(true) && a.bool("ripple") != Some(true) => "takes keep_sync with ripple=true only: nothing else moves",
        ("trim", "extend") if a.bool("keep_sync") == Some(true) && a.str("mode") != Some("ripple") => "takes keep_sync with mode=ripple only: nothing else moves",
        ("trim", "dynamic") if a.bool("keep_sync") == Some(true) && a.str("mode").is_some_and(|m| m != "ripple") => "takes keep_sync with mode=ripple only: nothing else moves",
        ("trim", "ripple" | "to_playhead" | "extend" | "dynamic") if a.bool("keep_sync") == Some(true) && has("ripple_tracks") => "takes keep_sync or ripple_tracks, not both: with keep_sync every track follows",
        ("trim", "ripple" | "dynamic") if a.bool("keep_sync") == Some(true) && a.list("edits").len() > 1 => "takes one edit with keep_sync: clip and edge",
        ("trim", "extend") if has("ripple_tracks") && a.str("mode") != Some("ripple") => "takes ripple_tracks with mode=ripple only: nothing else moves",
        ("speed", "set") if !["speed", "percent", "fps", "duration", "mode", "reverse", "preserve_pitch"].iter().any(|k| has(k)) => "needs speed (a factor: 2 is twice as fast), percent, fps, duration, mode, reverse or preserve_pitch",
        ("speed", "points") if !has("points") => "needs points: [{t, src}], local seconds of the clip and seconds of the source",
        ("speed", "quality") if !["mode", "flow_range", "flow_quality"].iter().any(|k| has(k)) => "needs mode (nearest, blend, optical_flow or ml), flow_range or flow_quality",
        ("speed", "curve") if !has("keys") => "needs keys: [{t, percent}], local seconds of the clip and the speed there",
        ("speed", "stretch") if !has("percent") => "needs percent: the speed of the stretch at 'at' (default the playhead)",
        ("speed" | "grade" | "grade_version", _) if has("clip") && has("clips") => "takes clip or clips, not both",
        ("color_manage", "input_lut") if a.str("lut") == Some("") && ["lut_input", "lut_output", "lut_mix", "look", "look_mix"].iter().any(|k| has(k)) => "takes the LUT away when lut is empty: nothing else goes with that",
        ("lut", "apply") | ("grade", "set_curve") if has("targets") && ["clip", "clips", "node"].iter().any(|k| has(k)) => "takes targets, or clips and node, not both",
        ("lut", "apply") if a.str("stage") == Some("camera") && (has("targets") || has("node")) => "puts a LUT into a node (node, targets) or, with stage=camera, into the camera transform of clips, not both",
        ("lut", "apply" | "preview") if has("lut_input") && a.str("stage") != Some("camera") => "takes lut_input with stage=camera only: a node works on the timeline's space",
        ("grade", "look" | "pipeline") if has("node") && !a.str("node").is_some_and(|n| n.starts_with("node:")) => "is for the clip: give clips (the address of a node, node:<clip>/<node>, names its clip)",
        ("grade", "look") if has("mix") && has("look_mix") => "takes mix or look_mix, not both",
        ("grade", "look") if has("lut") && has("look") => "takes lut or look, not both: they are two names of one thing here",
        ("grade_node", "paste") if has("still") && has("path") => "takes still or path, not both",
        ("grade_node", "copy") if has("windows") && (has("nodes") || has("node")) => "takes windows or nodes, not both",
        ("keyframe", "add" | "ease") if has("preset") && ["interp", "ease", "handles"].iter().any(|k| has(k)) => "takes preset, or interp, ease and handles, not both",
        ("keyframe", "ease") if !["preset", "interp", "ease", "handles"].iter().any(|k| has(k)) => "needs interp, ease, handles or preset",
        ("keyframe", "add") if ["value", "v", "vec"].iter().filter(|k| has(k)).count() > 1 => "takes one of value, v and vec",
        ("fx", "list") if has("text") && (has("target") || has("clips")) => "takes text to look for effects there are, or target and clips to list what these have, not both",
        ("library", "save") if has("from") && has("type") => "takes from or type, not both",
        ("library", "save") if has("kind") && !has("from") => "takes kind with from=clip:<id>: of type it is said already",
        ("library", "save") if has("edge") && has("kind") => "takes edge for a transition, or kind for effects, not both",
        ("library", "save") if has("edge") && !a.str("from").is_some_and(|f| !f.starts_with("fx:")) => "takes edge with from=clip:<id> only",
        ("audio_process", "normalize") if has("clips") && has("target") => "takes clips or target=master, not both",
        ("audio_process", "normalize") if has("clips") && (has("from") || has("to")) => "measures clips as long as they are: from and to are for target=master",
        ("audio_process", "normalize") if has("target") && has("relative") => "takes relative with clips only",
        ("comp", "effect") if has("clip") && has("clips") => "takes clip or clips, not both",
        ("comp", "effect") if has("comp") && has("name") => "takes name for a new composition: comp names one that is there",
        ("comp", o) if !matches!(o, "effect" | "unique") && has("comp") && has("clip") => "takes comp or the clip that uses it, not both",
        ("comp", o) if o != "unique" && has("fx") && !has("clip") => "takes fx with the clip that has it",
        ("comp", "kinds") if has("kind") && has("category") => "takes kind or category, not both",
        ("comp", "add") if has("after") && has("to") => "takes after or to, not both: after puts the node behind another one, to puts it into a wire or connects it",
        ("comp", "add") if has("script") && a.get("values").and_then(|v| v.get("code")).is_some() => "takes script or values.code, not both",
        ("comp", "annotate") if has("mark") && has("note") => "takes mark or note, not both: mark names one that is there, note makes another",
        ("comp", "annotate") if a.bool("remove") == Some(true) && !has("mark") => "takes remove with mark: which one",
        ("comp", "add") if has("port") && !has("to") => "takes port with to: it is a port of that node",
        ("mask", "object") if has("text") && (has("point") || has("subject")) => "takes text, or point and subject: text says what it is",
        ("mask", "add") if (has("point") || has("at")) && a.str("shape") != Some("face") => "takes point and at with shape=face: they say which face",
        ("mask", "add") if has("points") && a.str("shape") == Some("face") => "takes points with shape=path: a face is found",
        ("comp" | "mask", "shape_add" | "add") if has("points") && matches!(a.str("shape"), Some("ellipse" | "rectangle")) => "takes points with shape=path: an ellipse and a rectangle have their own",
        ("comp" | "mask", "shape_add" | "shape_set" | "add" | "set") if has("smooth") && !has("points") && (t.name, op) != ("comp", "add") && (t.name, op) != ("comp", "set") => "takes smooth with points",
        ("comp", "shape_set") if has("key") && !has("points") => "takes key with points: they are the keyed state",
        ("mask", "set") if has("key") && !has("points") && !has("expand") => "takes key with points or expand: they are the keyed state",
        ("comp", "shape_set") if has("at") && !has("points") && !has("interp") => "takes at with points or interp",
        ("mask", "set") if has("at") && !has("points") && !has("expand") => "takes at with points or expand",
        ("comp", "shape_set") if !["points", "interp", "op_with", "invert", "opacity", "feather", "name", "enabled"].iter().any(|k| has(k)) => "needs points, interp, op_with, invert, opacity, feather, name or enabled: there is nothing to change",
        ("mask", "set") if !["points", "op_with", "invert", "opacity", "feather", "expand", "enabled"].iter().any(|k| has(k)) => "needs points, op_with, invert, opacity, feather, expand or enabled: there is nothing to change",
        ("mask", "place") if has("at") && a.bool("key") != Some(true) => "takes at with key=true: without it the place is one for all times",
        ("comp", "macro_add") if has("name") && has("path") => "takes name or path, not both",
        ("link", "remove") if has("at") && a.bool("bake") != Some(true) => "takes at with bake=true",
        ("generator", "add") if has("clip") && a.str("type") != Some("callout.magnifier") => "takes clip with type=callout.magnifier only: the others are clips of their own (at, dur, track)",
        ("generator", "add") if a.str("type") == Some("callout.magnifier") && has("track") => "takes no track with type=callout.magnifier: it is an effect of the clip",
        ("generator", "add") if ["smooth", "open"].iter().any(|k| has(k)) && !has("points") => "takes smooth and open with points",
        ("subtitle", "shift" | "snap" | "words" | "replace") | ("title", "replace") if has("track") && (has("clips") || has("clip")) => "takes clips or track, not both",
        ("subtitle", "snap") if has("within") && a.str("to") == Some("speech") => "takes within with to=edits: what is said is found by its text",
        ("subtitle", "export") if has("track") && has("tracks") => "takes track or tracks, not both",
        ("title", "style" | "ruby") if !has("find") && ["nth", "regex", "case", "whole"].iter().any(|k| has(k)) => "takes nth, regex, case and whole with find",
        ("title", "watermark") if a.bool("remove") == Some(true) && ["text", "media", "position", "size", "opacity", "margin", "from", "to"].iter().any(|k| has(k)) => "takes nothing else with remove=true",
        ("motion_track", "attach") if has("points") && has("target") => "takes points (what is followed now) or target (what is tracked already), not both",
        ("title", "template_save") if has("clip") && has("clips") => "takes clip or clips, not both",
        ("title", "template_apply") if has("name") && has("path") => "takes name or path, not both",
        ("transition", "toggle") if a.str("to") == Some("cut") && ["type", "dur", "align", "values", "handles"].iter().any(|k| has(k)) => "takes nothing of a transition with to=cut: it is taken away",
        ("transition", "toggle") if a.str("to") == Some("smooth") && has("type") => "takes type with to=dissolve: a smooth cut is one of its own (morph_cut)",
        ("transition", "toggle" | "replace" | "copy" | "check" | "preset_apply" | "set") if has("edits") && has("clips") => "takes edits or clips, not both",
        ("transition", "replace") if [has("edits") || has("clips"), has("track"), a.bool("everywhere") == Some(true)].iter().filter(|x| **x).count() > 1 => "takes edits, clips, track or everywhere=true, one of them",
        ("transition", "default") if a.bool("reset") == Some(true) && ["type", "dur", "align", "values"].iter().any(|k| has(k)) => "takes nothing but sound with reset=true",
        ("transcript", "get" | "search") if has("speaker") && has("name") => "takes speaker or name, not both: one person is meant",
        ("transcript", "get") if has("words") && (has("from") || has("to")) => "takes words or from and to, not both",
        ("transcript", "search") if has("ids") && a.str("in") == Some("timeline") => "looks for ids in media: not with in=timeline",
        ("transcript", "search") if a.bool("mark") == Some(true) && (has("ids") || a.str("in") == Some("media")) => "takes mark for what is said on a timeline: not with ids or in=media",
        ("subtitle", "export") if a.str("speakers") == Some("color") => "takes speakers=name: a colour is a style of the captions",
        ("transcript", "import") if has("path") && has("items") => "takes path or items, not both",
        ("transcript", "import") if a.bool("corrected") == Some(true) && (has("items") || has("language")) => "takes corrected with path: the words are those of the transcript that is there, in its language",
        ("transcript", "export") if has("words") && (has("from") || has("to")) => "takes words or from and to, not both",
        ("transcript", "export") if has("speaker") && has("name") => "takes speaker or name, not both: one person is meant",
        ("transcript", "speaker") if has("words") && has("into") => "takes words or into, not both: words are given to the speaker, into makes it part of another one",
        ("transcript", "speaker") if !["name", "color", "into", "words"].iter().any(|k| has(k)) => "needs name, color, into or words: there is nothing to change",
        ("transcript", "delete") if has("words") && has("text") => "takes words or text, not both",
        ("transcript", "delete") if has("all") && !has("text") => "takes all with text: every place where it is said",
        ("transcript", "place") if has("words") && (has("from") || has("to")) => "takes words or from and to, not both",
        ("transcript", "place") if has("handles") && !has("words") => "takes handles with words: from and to are exact",
        ("transcript", "place") if has("at") && a.str("mode") == Some("append") => "takes no at with mode=append: it goes behind the last clip",
        ("transcript", "assemble") if has("text") && has("path") => "takes text or path, not both",
        ("transcript", "assemble") if has("name") && has("timeline") => "takes name for a new timeline: timeline is one that is there",
        ("assemble", "music") if has("ids") && has("music") => "takes ids or music, not both: they name the same here",
        ("variant", "create" | "shorts") if has("shape") && has("size") => "takes shape or size, not both",
        ("frame_get", "clip") if has("ids") && has("clip") => "takes clip or ids, not both",
        ("frame_get", "clip") if has("clip") && (has("from") || has("to")) => "takes clip or from and to, not both: a clip is shown whole",
        ("frame_get", "clip") if a.str("as") == Some("video") && (has("max_tokens") || has("fps")) => "takes max_tokens and fps with as=strip",
        ("frame_get", "clip") if a.str("as") != Some("video") && has("width") => "takes width with as=video",
        ("frame_get", "clip") if a.str("as") != Some("video") && has("max_bytes") && a.bool("embed") != Some(true) => "takes max_bytes with as=video, or with embed=true: a strip of so many tokens, and its sound",
        ("frame_get", "pixel") if has("at") && has("clip") && a.bool("raw") != Some(true) => "takes at or clip, not both (with raw=true clip says whose source side, and at when)",
        ("frame_get", "pixel") if has("ids") && has("clip") => "takes ids or clip, not both",
        ("frame_get", "pixel") if has("bypass_grades") && (has("ids") || a.bool("raw") == Some(true)) => "takes bypass_grades for frames of the timeline: media and raw=true have no grade",
        ("grade", "pick") if ["xy", "patch", "points"].iter().filter(|k| has(k)).count() != 1 => "takes one of xy (a place), patch (two corners) and points (a sweep)",
        ("ui_control", "play") if a.bool("review") == Some(true) && has("speed") => "takes speed or review=true, not both: a review has the speeds of its clips",
        ("grade", "save") if has("memory") && (has("name") || has("album")) => "takes memory (a place that has its name), or name and album",
        ("grade", "load") if has("memory") && has("path") => "takes path or memory, not both",
        ("grade", "ripple") if has("clips") && has("group") => "takes clips or group, not both",
        ("grade", "pick_grey") if has("keep") => "takes keep for pick_white and pick_black only",
        ("prefs", "import") if has("overwrite") && a.bool("keep") != Some(true) => "takes overwrite with keep=true: the preset of this name is replaced",
        ("diagnostics", "get") if has("report") && has("section") => "takes report or section, not both",
        ("diagnostics", "get") if has("bundle") && has("report") => "takes bundle with section",
        ("audio_process", "bounce") if has("clips") && has("target") => "takes clips or target, not both",
        ("audio_process", "bounce") if has("clips") && (has("from") || has("to")) => "renders clips as long as they are: from and to are for a target",
        ("audio_process", "type_preset") if has("clean") && a.str("type").is_some_and(|t| t != "dialogue") => "takes clean with type=dialogue only",
        ("audio_process", "beats") if has("every") && a.bool("mark") == Some(false) => "takes every for what is marked: with mark=false nothing is",
        ("audio_automation", "write") if a.str("mode") == Some("read") => "writes nothing in mode=read: touch, latch, write or trim",
        ("audio_automation", "draw") if has("period") && matches!(a.str("shape"), None | Some("line" | "exp")) => "takes period with shape=sine, triangle or square only",
        ("audio_automation", "mode") if has("target") && has("targets") => "takes target or targets, not both",
        ("audio_bus", _) if has("source") && has("sources") => "takes source or sources, not both",
        ("audio_bus", "add") if has("how") && !has("source") && !has("sources") => "takes how with sources: nothing goes to the new bus without them",
        ("audio_bus", "add") if has("level") && a.str("how") != Some("send") => "takes level with how=send only: what is routed has no level of its own there",
        ("audio_bus", "group") if has("group") && has("name") => "takes name for a new group: it is named, or group names one that is there",
        ("audio_monitor", "signal") if has("every") && !matches!(a.str("signal"), None | Some("beep")) => "takes every with signal=beep only: the others go on",
        ("audio_monitor", "signal") if has("hz") && !matches!(a.str("signal"), None | Some("tone" | "beep")) => "takes hz with signal=tone or beep only",
        ("audio_record", "arm" | "start") if has("track") && has("tracks") => "takes track or tracks, not both",
        ("audio_record", "takes") if has("track") && has("clip") => "takes track or clip, not both",
        ("sound_library", "tag") if !has("add") && !has("remove") && !has("favourite") => "needs add, remove or favourite: there is nothing to do",
        ("sound_library", "tag") if has("path") && has("paths") => "takes path or paths, not both",
        ("sound_library", "add" | "audition") if has("path") && has("sound") => "takes path or sound, not both",
        ("sound_library", "add") if has("at") && a.str("mode") == Some("append") => "takes no at with mode=append: it puts the sound behind the last clip of the track",
        ("sound_library", "add") if a.str("mode") == Some("append") && matches!(a.str("sync"), Some("peak" | "mark")) => "takes sync with a time it is laid on: mode=append has none",
        ("sound_library", "add") if has("from") && a.str("sync") != Some("mark") => "takes from with sync=mark only: it is the place of the sound that lies on at",
        ("sound_library", "add") if !has("from") && a.str("sync") == Some("mark") => "needs from with sync=mark: the place of the sound that lies on at",
        ("sound_library", "add") if has("track") && a.str("mode") == Some("top") => "takes track or mode=top, not both: top looks for the first free track",
        ("place", _) if has("at") && matches!(a.str("mode"), None | Some("append")) => "takes no at with mode=append, which is what it does without mode: it puts the source behind the last clip. mode=overwrite, insert or on_top put it at `at`",
        ("place", _) if has("range") && a.str("mode") == Some("nearest_insert") => "takes no range with mode=nearest_insert: the cut that is nearest to at says where it goes",
        ("place", _) if has("linked") && !matches!(a.str("mode"), Some("insert" | "nearest_insert")) => "takes linked with mode=insert: only that cuts what it falls into",
        ("edit", "paste") if has("linked") && a.str("mode") != Some("insert") => "takes linked with mode=insert: only that cuts what it falls into",
        ("place", _) if has("fill") && a.str("mode") != Some("fit_to_fill") => "takes fill with mode=fit_to_fill only; duration in the source sets a length",
        _ => return edits(t.name, op, a, &has).map_or(Ok(()), |why| bail!("{what} {why}; nothing was done")),
    };
    bail!("{what} {why}; nothing was done")
}
/// The same of the editing tools of every day.
fn edits(tool: &str, op: &str, a: &Args, has: &dyn Fn(&str) -> bool) -> Option<&'static str> {
    let off = |k: &str| a.bool(k) == Some(false);
    let any = |l: &[&str]| l.iter().any(|k| has(k));
    Some(match (tool, op) {
        ("crop", "set") if !any(&["left", "right", "top", "bottom", "soft", "stays"]) => "needs left, right, top, bottom, soft or stays",
        ("fade", "set") if !any(&["in", "out", "curve", "curve_in", "curve_out"]) => "needs in, out, curve, curve_in or curve_out",
        ("fade", "set") if has("curve") && any(&["curve_in", "curve_out"]) => "takes curve, or curve_in and curve_out, not both",
        ("duration", "set") if has("ripple_tracks") && off("ripple") => "takes no ripple_tracks with ripple=false: nothing else moves then",
        ("gap", "trim") if has("ripple_tracks") && off("ripple") => "takes no ripple_tracks with ripple=false: nothing else moves then",
        ("gap", "trim") if has("linked") && !off("ripple") => "takes linked with ripple=false only: with a ripple no clip is trimmed",
        ("nudge", _) if has("step") && !has("steps") => "takes step with steps only: how many of them",
        ("nudge", "cuts") if has("ripple_tracks") && a.str("how") != Some("ripple") => "takes ripple_tracks with how=ripple only",
        ("pan_zoom", "set") if has("amount") && !has("preset") => "takes amount with preset only: start and end say themselves how large they are",
        ("pan_zoom", "set") if has("lock") && has("preset") => "takes lock with start and end only: presets have the shape of the frame",
        ("match_frame", "source" | "elsewhere") if has("clip") && has("track") => "takes clip or track, not both",
        ("match_frame", "uses") if has("clip") && has("media") => "takes media or clip, not both",
        ("replace", "clip") if any(&["at", "source_at"]) && a.str("align") != Some("playhead") => "takes at and source_at with align=playhead only",
        ("still_export", "plan") if a.str("as").unwrap_or("markers") != "markers" && any(&["color", "from", "to"]) => "takes color, from and to with as=markers only",
        ("still_export", "plan") if a.str("as") != Some("clips") && any(&["clips", "which"]) => "takes clips and which with as=clips only",
        ("still_export", "plan") if a.str("as") != Some("times") && has("at") => "takes at with as=times only",
        ("still_export", _) if has("quality") && !matches!(a.str("format"), Some("jpg" | "heic")) => "takes quality with format=jpg or heic only: the other formats lose nothing",
        ("timeline_build", "media") if has("media") && any(&["bin", "text"]) => "takes media, or bin and text, not both",
        ("timeline_build", "media") if has("transition_length") && !has("transition") => "takes transition_length with transition only",
        ("timeline_build", "media") if off("video") && off("audio") => "needs video or audio: without both there is nothing to put on the timeline",
        ("media_analyze", "palette") if has("dur") && a.bool("add") != Some(true) => "takes dur with add=true only: how long it stands on the timeline",
        ("cache", "set") if !any(&["mode", "scale", "format", "days", "on_battery", "folder"]) => "needs mode, scale, format, days, on_battery or folder",
        ("cache", "keep" | "let_go") if !has("of") => "needs of: the effects, nodes, clips and tracks (fx:88, node:12/3, clip:12, track:V2)",
        ("cache", "clear") if any(&["from", "to", "clips", "of"]) && a.str("what") != Some("range") => "takes from, to, clips and of with what=range only",
        ("cache", "clear") if has("project") && a.str("what") != Some("project") => "takes project with what=project only",
        ("cache", "clear") if has("days") && a.str("what") != Some("unused") => "takes days with what=unused only",
        ("cache", "clear") if a.str("what") == Some("range") && !any(&["from", "to", "clips", "of"]) => "needs from, to, clips or of with what=range",
        ("cache", _) if has("clips") && any(&["from", "to"]) => "takes clips, or from and to, not both",
        ("cache", _) if has("of") && any(&["from", "to", "clips"]) => "takes of, or clips, or from and to, one of them",
        ("tasks", "pause" | "resume") if has("id") && has("all") => "takes id or all, not both",
        ("tasks", "pause" | "resume") if !has("id") && a.bool("all") != Some(true) => "needs id, or all=true",
        ("media_sync" | "multicam", _) if has("offsets") && a.str("method") != Some("offset") => "takes offsets with method=offset only",
        ("media_sync" | "multicam", _) if has("marker") && a.str("method") != Some("marker") => "takes marker with method=marker only",
        ("media_sync" | "multicam", _) if has("distances") && silent(a) => "takes distances where sound is compared only (method=waveform or auto)",
        ("media_sync" | "multicam", _) if has("max_offset") && silent(a) => "takes max_offset where sound is compared only (method=waveform or auto)",
        ("media_sync" | "multicam", _) if has("least") && silent(a) => "takes least where sound is compared only (method=waveform or auto)",
        ("multicam", "create") if has("media") && has("angles") => "takes media, or angles that name them, not both",
        ("multicam", "switch") if has("cuts") && any(&["at", "angle"]) => "takes cuts, or at and angle, not both",
        ("multicam", "audio") if has("mode") && has("sound") => "takes mode or sound, not both: they are two names of one thing here",
        ("multicam", _) if has("clip") && has("multicam") => "takes clip or multicam, not both",
        ("multicam" | "take", _) if has("clip") && has("clips") => "takes clip or clips, not both",
        ("take", _) if has("ripple_tracks") && a.str("length") != Some("ripple") => "takes ripple_tracks with length=ripple only",
        ("trim", "dynamic") if has("edits") && any(&["clip", "edge"]) => "takes edits, or clip and edge, not both",
        ("trim", "dynamic") if has("clip") && !has("edge") => "needs edge=head or edge=tail",
        ("trim", "dynamic") if [has("to"), has("delta"), any(&["rate", "seconds"])].iter().filter(|x| **x).count() != 1 => "needs one of to, delta, or rate and seconds",
        ("trim", "dynamic") if has("rate") != has("seconds") => "needs rate and seconds together",
        ("trim", "dynamic") if has("ripple_tracks") && !matches!(a.str("mode"), None | Some("ripple")) => "takes ripple_tracks with mode=ripple only",
        ("media_text", _) if has("clip") && has("offset") => "takes clip or offset, not both",
        ("render_preset", "update") if !any(&["job", "values", "name", "icon", "note"]) => "needs job, values, name, icon or note",
        ("render_preset", "export") if has("id") && has("ids") => "takes id or ids, not both",
        ("render_preset", "export") if has("path") && has("folder") => "takes path (of one preset) or folder, not both",
        ("conform", "report") if has("overwrite") && !has("path") => "takes overwrite with path only: without it nothing is written",
        ("macro", "set") if !any(&["steps", "params", "note"]) => "needs steps, params or note",
        ("media_manage", _) if has("ids") && has("timelines") && !has("handles") => "takes ids or timelines, not both (with handles timelines say which uses of ids count)",
        ("media_subclip", "create") if has("id") && has("clip") => "takes id or clip, not both",
        ("media_subclip", "create") if !has("clip") && any(&["from", "to"]) => "takes from and to with clip only: they are times of the timeline (in and out are of the media)",
        ("media_subclip", "create") if any(&["from", "to"]) && any(&["in", "out"]) => "takes from and to (times of the timeline) or in and out (of the media), not both",
        ("media_subclip", "set") if !any(&["in", "out"]) => "needs in or out",
        ("media_usage", "remove") if has("what") && has("ids") => "takes what or ids, not both",
        ("project_manager", "library_remove") if has("name") && has("library") => "takes name or library, not both: they are two names of one thing here",
        ("project_package", "restore") if any(&["search", "discard"]) && off("open") => "takes search and discard where the project is opened only, not with open=false",
        ("project_template", "new") if has("overwrite") && !has("path") => "takes overwrite with path only",
        ("project_template", "remove") if has("template") && has("name") => "takes template or name, not both: they are two names of one thing here",
        ("report", "write") => return report(a, has),
        ("timeline_index", "markers" | "find") if has("label") => "takes label (a label colour) with op=events only",
        ("review", "set") if !any(&["text", "at", "dur", "shapes"]) => "needs text, at, dur or shapes",
        ("review", "publish") if has("movie") && has("height") => "takes height without movie only: it is of the movie that is rendered for the page",
        ("snapshot", "set") if !any(&["name", "note"]) => "needs name or note",
        ("variables", "expand" | "rename") if has("clips") && has("ids") => "takes clips or ids, not both",
        ("variables", "expand") if has("start") && !any(&["clips", "ids"]) => "takes start with clips or ids only: {index} counts them",
        ("media_get", _) if any(&["at", "order"]) && a.str("as") != Some("tape") => "takes order and at with as=tape only",
        ("media_get", _) if any(&["from", "to"]) && a.str("as") != Some("tape") && !a.strings("fields").iter().any(|f| f == "peaks" || f == "rms") => "takes from and to with as=tape or fields=peaks only",
        ("media_get", _) if has("bins") && !a.strings("fields").iter().any(|f| f == "peaks" || f == "rms") => "takes bins with fields=peaks only",
        ("media_get", _) if any(&["fields", "limit", "offset"]) && a.str("as") == Some("tape") => "takes no fields, limit or offset with as=tape: all that was found is the tape",
        _ => return None,
    })
}
/// The filters of a list are of no use to the others.
fn report(a: &Args, has: &dyn Fn(&str) -> bool) -> Option<&'static str> {
    let list = a.str("list").unwrap_or("");
    let any = |l: &[&str]| l.iter().any(|k| has(k));
    let ext = file_ext(a.str("path").unwrap_or(""));
    Some(match list {
        _ if has("encoding") && !matches!(ext.as_str(), "csv" | "tsv") => "takes encoding with .csv and .tsv only",
        l if any(&["text", "from", "to"]) && !matches!(l, "events" | "shots" | "markers") => "takes text, from and to with list=events, shots and markers only",
        l if any(&["only", "gaps", "tracks", "label", "sort"]) && !matches!(l, "events" | "shots") => "takes only, gaps, tracks, label and sort with list=events and shots only",
        l if has("color") && l != "markers" => "takes color with list=markers only",
        l if has("what") && l != "media" => "takes what with list=media only",
        l if has("music_tracks") && l != "music" => "takes music_tracks with list=music only",
        l if has("stills") && !matches!(l, "events" | "shots" | "markers" | "comments" | "media") => "takes stills with list=events, shots, markers, comments and media only",
        _ => return None,
    })
}
/// Recordings are put on one clock by something else than their sound.
fn silent(a: &Args) -> bool {
    !matches!(a.str("method"), None | Some("auto" | "waveform"))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every operation says what it uses, every argument is used by an operation, and nothing is listed that is not there. A new operation, and a new
    /// argument, come here.
    #[test]
    fn every_operation_says_what_it_uses() {
        let mut bad = vec![];
        for t in tools::all() {
            let s = t.input_schema();
            let props: Vec<&String> = s["properties"].as_object().unwrap().keys().collect();
            let rows = USES.iter().find(|u| u.0 == t.name).map_or(&[][..], |u| u.1);
            let ops: Vec<&str> = rows.iter().map(|o| o.0).collect();
            let read: Vec<&str> = t.ops.iter().copied().filter(|o| !unread(t.name, o)).collect();
            if ops != read {
                bad.push(format!("{}: the operations are {:?}, the list has {ops:?}", t.name, t.ops))
            }
            for (o, r) in rows {
                let args: Vec<&str> = r.split(' ').filter(|x| !x.is_empty()).collect();
                for a in &args {
                    if !props.iter().any(|p| p == a) || ALL.contains(a) || args.iter().filter(|x| x == &a).count() > 1 {
                        bad.push(format!("{} op={o}: '{a}' is no argument of its own, or twice", t.name))
                    }
                }
            }
            for p in props.iter().filter(|p| !ALL.contains(&p.as_str())) {
                if !rows.is_empty() && takers(t.name, p).is_empty() && read.len() == t.ops.len() {
                    bad.push(format!("{}: no operation uses '{p}'", t.name))
                }
            }
        }
        for (t, ops, _) in UNREAD {
            match find(t) {
                None => bad.push(format!("{t} is no tool")),
                Some(d) => bad.extend(ops.split(' ').filter(|o| !o.is_empty() && !d.ops.contains(o)).map(|o| format!("{t} has no op={o}"))),
            }
        }
        for u in USES {
            assert!(find(u.0).is_some(), "{} is no tool", u.0);
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
    /// What an operation does not use is refused by its name, with the operations that do; every operation with every argument of its tool.
    #[test]
    fn what_is_not_used_is_refused() {
        crate::doors::with_all(); // what this version holds back is tested as if it were there
        let app = App::new(pn_engine::Engine::new());
        let rev = app.engine.doc.revision();
        let (mut n, mut other, mut bad) = (0, vec![], vec![]);
        for t in tools::all().iter().filter(|t| !t.ops.is_empty()) {
            let s = t.input_schema();
            for op in t.ops {
                for (k, p) in s["properties"].as_object().unwrap() {
                    // (read as another one's name)
                    if takes(t.name, op, k) || crate::args::other_name_of(t.name, op, k).is_some() {
                        continue;
                    }
                    n += 1;
                    // a value that the schema takes
                    let v = match p["type"].as_str() {
                        _ if p["enum"].is_array() => p["enum"][0].clone(),
                        Some("boolean") => json!(true),
                        Some("number" | "integer") => p["minimum"].as_f64().map_or(json!(1), |m| json!(m.max(1.0).min(p["maximum"].as_f64().unwrap_or(m.max(1.0))))),
                        Some("array") if p["items"]["type"].is_array() => json!([[0, 0]]),
                        Some("array") => {
                            let one = if p["items"]["type"] == "number" || p["items"]["type"] == "integer" { json!(if p["items"]["maximum"].as_f64().is_some_and(|m| m < 64.0) { 1 } else { 64 }) } else if p["items"]["type"] == "object" { json!({}) } else if p["items"]["type"] == "array" { json!([0, 0]) } else if p["items"]["enum"].is_array() { p["items"]["enum"][0].clone() } else { json!("x") };
                            json!(vec![one; p["minItems"].as_u64().unwrap_or(1).max(1) as usize])
                        }
                        Some("object") => json!({}),
                        _ => json!("1"),
                    };
                    let mut a = json!({"op": op, k: v});
                    for r in s["required"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|r| *r != "op" && r != k) {
                        a[r] = json!("x")
                    }
                    // (or as another word for what it uses)
                    if let Some(x) = crate::otherwise::read(&app, t.name, &a) {
                        other.push(format!("{} {a}: {x:?}", t.name));
                        continue;
                    }
                    for actor in ["agent:t", "cli"] {
                        match app.call(&Ctx { actor, ..Ctx::none() }, t.name, a.clone()) {
                            Ok(_) => bad.push(format!("{} {a} is taken", t.name)),
                            Err(e) => {
                                let e = format!("{e:#}");
                                let by = takers(t.name, k);
                                if !(e.contains(&format!("does not take {k} ")) && by.iter().all(|o| e.contains(&format!("op={o}")))) {
                                    bad.push(format!("{} {a}: {e}", t.name))
                                }
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(app.engine.doc.revision(), rev);
        println!("{} of {n} are read as another word: {other:#?}", other.len());
        assert!(bad.is_empty() && n > 2500 && other.len() * 8 < n, "{n} pairs, {} read as others; {} of {:#?}", other.len(), bad.len(), &bad[..bad.len().min(30)]);
    }
    /// Tools whose operations work with the disk, with jobs or the analysis of pictures, or with other tools: their rows are read by a person.
    const OUTSIDE: &[&str] = &[
        "ui_control", "project", "prefs", "media_analyze", "media_proxy", "media_transcode", "motion_track", "stabilize", "mask", "render", "job", "media_relink", "media_browse",
        "immersive", "photo", "openfx", "interchange", "library", "still_export", "playback", "cache", "tasks", "render_in_place", "media_text", "render_preset", "conform", "help", "keywords", "macro", "media_location", "media_manage", "project_check",
        "project_manager", "project_package", "project_template", "report", "shared_bin", "timeline_backup",
    ];
    /// What an operation says that it uses it looks at. (Looked at by the operation itself; what the common part of a call looks at does not count.)
    #[test]
    fn what_is_used_is_looked_at() {
        crate::doors::with_all(); // what this version holds back is tested as if it were there
        let home = Home::new();
        let r = FrameRate::new(25, 1);
        let dur = Time::SECOND * 60;
        let mut p = Project::default();
        let info = MediaInfo {
            duration: dur,
            video: vec![VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1500, duration: dur, par: 1.0, ..Default::default() }],
            audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: dur, ..Default::default() }],
            ..Default::default()
        };
        for n in ["a", "b"] {
            p.add_media(MediaItem { name: n.into(), path: format!("/nowhere/{n}.mov"), offline: true, info: info.clone(), ..Default::default() });
        }
        let app = App::new(pn_engine::Engine::with(Document::new(p)));
        let out = std::env::temp_dir().join(format!("pn-uses-{}", std::process::id()));
        std::fs::create_dir_all(&out).unwrap();
        let file = out.join("new.png");
        let call = |t: &str, a: Value| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, t, a);
        let ok = |t: &str, a: Value| call(t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
        let id = |v: &Value| v.as_str().map(str::to_string).unwrap_or_else(|| panic!("{v}"));
        ok("timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [64, 64]}));
        let shot: Vec<String> = (0..3).map(|_| id(&ok("place", json!({"source": {"media": "media:1", "in": 10, "out": 14}}))["video"][0])).collect();
        let title = id(&ok("title", json!({"op": "add", "text": "t", "at": 1, "dur": 2, "track": "V2"}))["clip"]);
        ok("grade_node", json!({"op": "add", "clip": shot[0]}));
        let node = format!("node:{}/{}", &shot[0][5..], app.project().active().unwrap().clip(parse_id(&shot[0]).unwrap()).unwrap().grade.as_ref().unwrap().output);
        let find = |v: &Value, k: &str| v.to_string().split(|c: char| !(c.is_alphanumeric() || c == ':')).find(|x| x.starts_with(&format!("{k}:"))).map(str::to_string);
        let window = find(&ok("grade_node", json!({"op": "window_add", "clip": shot[0], "node": node, "shape": "circle"})), "window").unwrap();
        let fx = format!("fx:{}", ok("fx", json!({"op": "add", "target": shot[0], "type": "gaussian_blur"}))["fx"][0].as_str().and_then(parse_id).unwrap());
        ok("keyframe", json!({"op": "add", "target": shot[0], "param": "opacity", "at": 1, "value": 0.5}));
        let mark = format!("marker:{}", ok("marker", json!({"op": "add", "at": 2, "name": "m"}))["id"]);
        ok("subtitle", json!({"op": "add", "text": "one two", "at": 0, "dur": 2}));
        let sub = format!("clip:{}", app.project().active().unwrap().subs[0].clips[0].id);
        ok("media_set", json!({"op": "bin_create", "name": "B"}));
        let bins = out.join("b.pouncebin");
        ok("bin_file", json!({"op": "export", "bin": "B", "path": bins}));
        ok("grade_version", json!({"op": "add", "clips": [shot[0]], "name": "2"}));
        ok("grade_group", json!({"op": "add", "clips": [shot[1]], "name": "g"}));
        let group = format!("group:{}", app.project().groups[0].id);
        app.engine
            .doc
            .edit("still", "", |p| {
                let grade = p.active().and_then(|s| s.clip(parse_id(&shot[0])?)).and_then(|c| c.grade.clone()).unwrap();
                let id = p.new_id();
                p.stills.push(Still { id, name: "s".into(), grade, ..Default::default() });
                Ok(())
            })
            .unwrap();
        let still = format!("still:{}", app.project().stills[0].id);
        ok("audio_bus", json!({"op": "add", "name": "b", "sources": ["A2"], "how": "send"}));
        ok("audio_bus", json!({"op": "group", "name": "Voices", "sources": ["A1"]}));
        ok("audio_bus", json!({"op": "link", "name": "Beds", "sources": ["A1", "B1"]}));
        let comp = id(&ok("comp", json!({"op": "create", "name": "c"}))["comp"]);
        let comp_node = id(&ok("comp", json!({"op": "add", "comp": comp, "kind": "gen.solid", "to": 0}))["node"]);
        ok("transition", json!({"op": "set", "clips": [shot[1]], "edge": "head", "type": "cross_dissolve", "dur": "4f"}));
        ok("edit", json!({"op": "copy", "clips": [shot[0]]}));
        ok("take", json!({"op": "add", "clip": shot[2], "media": ["media:2"]}));
        let cams = id(&ok("multicam", json!({"op": "create", "media": ["media:1", "media:2"], "method": "start", "name": "cams", "place": true}))["placed"]["video"][0]);
        for n in ["s1", "s2"] {
            ok("snapshot", json!({"op": "add", "name": n}));
        }
        let comment = id(&ok("review", json!({"op": "add", "at": 1, "text": "x"}))["id"]);
        let part = id(&ok("media_subclip", json!({"op": "create", "id": "media:1", "in": 1, "out": 2}))["id"]);
        let start = app.engine.doc.revision();
        let sample = |t: &str, k: &str, p: &Value| -> Value {
            let list = p["type"] == "array";
            let one = |s: &str| if list { json!([s]) } else { json!(s) };
            match (t, k) {
                ("media_sync" | "multicam", "method") => json!("start"),
                _ if p["enum"].is_array() => p["enum"][0].clone(),
                (_, "clip" | "clips" | "target" | "targets") if t == "title" => one(&title),
                ("multicam", "clip" | "clips") => one(&cams),
                ("multicam", "angles") => json!([{"name": "a", "media": ["media:1"]}, {"name": "b", "media": ["media:2"]}]),
                ("multicam", "angle" | "to") => json!(1),
                ("multicam", "cuts") => json!([{"at": format!("{cams}.mid"), "angle": 1}]),
                ("multicam", "offsets" | "distances") => json!([1]),
                ("multicam", "reference") => json!("media:2"),
                ("take", "clip" | "clips") => one(&shot[2]),
                ("snapshot", "id") => json!("s1"),
                ("snapshot", "with") => json!("s2"),
                ("variables", "clips") => one(&title),
                ("media_subclip", "id" | "ids") => one(&part),
                ("review", "id" | "ids") => one(&comment),
                ("marker", "shapes") => json!([{"kind": "arrow", "points": [[0.1, 0.1], [0.2, 0.2]]}]),
                ("review", "shapes") => json!([{"kind": "line", "points": [[0.1, 0.1], [0.2, 0.2]]}]),
                ("media_sync", "clips") => json!(&shot[..2]),
                ("trim", "edits") => json!([{"clip": shot[0], "edge": "tail"}]),
                ("gap", "gaps") => one("V2@0.5s"),
                ("gap", "source") => json!({"media": "media:1", "in": 1, "out": 2}),
                (_, "colors") => one("pink"),
                ("media_table", "cells") => json!([{"id": "media:1", "column": "scene", "value": "1"}]),
                ("nudge", "cuts") => json!([format!("{}.head", shot[1])]),
                ("nudge", "by" | "step") => json!("1f"),
                ("replace", "with") => json!("media:2"),
                ("match_frame", "source_at") => json!(11),
                ("speed", "segments") => json!([{"part": 0.5, "percent": 50}, {"part": 0.5, "percent": 100}]),
                ("timeline_build", "size") => json!([64, 64]),
                ("subtitle", "clip" | "clips") => one(&sub),
                ("subtitle", "track" | "tracks" | "with") => one("S1"),
                ("audio_automation", "target" | "targets") => one("track:A1"),
                ("audio_automation", "param") => json!("volume"),
                ("audio_automation", "points") => json!([[0, 0], [1, -3]]),
                ("audio_automation" | "audio_process", "from") => json!("1"),
                ("audio_automation" | "audio_process", "to") => json!("2"),
                ("audio_bus", "source" | "sources") => one("A1"),
                ("audio_bus", "bus" | "to") => json!("B1"),
                ("audio_bus", "index") => json!(0),
                ("audio_bus", "group") => json!("Voices"),
                ("audio_bus", "link") => json!("Beds"),
                ("audio_bus", "params") => json!(["pan"]),
                ("audio_monitor", "channels" | "trim" | "delay") => json!([1, 2]),
                ("audio_monitor", "device") => json!("default"),
                ("audio_monitor", "reference") => json!(-6),
                ("audio_monitor", "source") => json!("main"),
                ("audio_bus", "values") => json!({"solo": true}),
                ("audio_record", "track") => json!("A1"),
                ("link", "target") => json!(format!("{}.opacity", shot[0])),
                ("link", "expression") => json!("1"),
                ("generator", "type") => json!("shape"),
                ("comp", "comp") => json!(comp),
                ("comp", "node" | "nodes" | "from" | "after") => one(&comp_node),
                ("comp", "to") => json!(0),
                ("comp", "kind") => json!("transform"),
                ("grade" | "grade_node", "targets") => one(&node),
                (_, "clip" | "clips" | "target" | "targets" | "reference") => one(&shot[0]),
                ("grade_node", "from" | "to" | "after") | (_, "node" | "nodes") => one(&node),
                ("grade", "from") => one(&shot[0]),
                (_, "window" | "windows") => one(&window),
                (_, "fx" | "fxs") if t == "fx" => one(&fx),
                (_, "ids" | "media") => one("media:1"),
                (_, "source") => json!("media:1"),
                (_, "bin" | "parent") => json!("B"),
                (_, "track" | "tracks") => one("V1"),
                (_, "param") => json!("opacity"),
                (_, "group") => json!(group),
                ("marker", "id") => json!(mark),
                ("assistants", "id") => json!("cursor"),
                ("capture", "rate") => json!(30),
                ("device", "control") => json!("cc/1/1"),
                (_, "still") | ("still", "id") => json!(still),
                ("fx", "type") => json!("gaussian_blur"),
                ("timeline", "size") => json!([64, 64]),
                ("audio_measure", "rate") => json!(16000),
                ("audio_measure", "size") => json!(1024),
                ("audio_process", "samples") => json!([0.1, 0.0]),
                ("audio_process", "ref") => json!("media:1"),
                ("audio_process", "kinds") => json!(["level"]),
                ("audio_process", "amounts") => json!({"level": 50}),
                (_, "rate") => json!("25"),
                (_, "match") => json!("model:x"),
                ("bin_file", "path") => json!(bins),
                (_, "path") => json!(file),
                (_, "ripple_tracks") => json!("all"),
                ("speed", "points") => json!([{"t": 0, "src": 0}, {"t": 1, "src": 1}]),
                ("speed", "keys") => json!([{"t": 0, "percent": 100}, {"t": 1, "percent": 50}]),
                (_, "ease") => json!([0.1, 0.1, 0.9, 0.9]),
                (_, "lut" | "look") => json!("builtin:alpine"),
                (_, "points") => json!([[0, 0], [0.5, 0], [0.5, 0.5]]),
                _ => match p["type"].as_str() {
                    Some("boolean") => json!(true),
                    Some("number" | "integer") => p["minimum"].as_f64().map_or(json!(1), |m| json!(m.max(1.0).min(p["maximum"].as_f64().unwrap_or(m.max(1.0))))),
                    Some("array") => {
                        let one = match p["items"]["type"].as_str() {
                            Some("number" | "integer") => json!(1),
                            Some("object") => json!({"at": 1, "dur": 1, "text": "x"}),
                            _ if p["items"]["enum"].is_array() => p["items"]["enum"][0].clone(),
                            _ => json!("1"),
                        };
                        json!(vec![one; p["minItems"].as_u64().unwrap_or(1).max(1) as usize])
                    }
                    Some("object") => json!({}),
                    _ => json!("1"),
                },
            }
        };
        let (mut n, mut left) = (0, vec![]);
        for t in tools::all().iter().filter(|t| !t.ops.is_empty() && !OUTSIDE.contains(&t.name)) {
            let s = t.input_schema();
            let props = s["properties"].as_object().unwrap();
            for op in t.ops {
                let Some(row) = row(t.name, op) else { continue };
                let row: Vec<&str> = row.split(' ').filter(|x| !x.is_empty()).collect();
                for k in &row {
                    n += 1;
                    // alone, with one other, with two others
                    let mut tries: Vec<Vec<&str>> = vec![vec![]];
                    tries.extend(row.iter().filter(|x| x != &k).map(|x| vec![*x]));
                    tries.extend(row.iter().flat_map(|x| row.iter().filter(move |y| y > &x).map(move |y| vec![*x, *y])).filter(|v| !v.contains(k)));
                    let met = tries.iter().any(|w| {
                        let mut a = json!({"op": op, *k: sample(t.name, k, &props[*k])});
                        for x in s["required"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|x| row.contains(x)) {
                            a[x] = sample(t.name, x, &props[x])
                        }
                        for x in w {
                            a[*x] = sample(t.name, x, &props[*x])
                        }
                        // (a picture is written into this test's own folder)
                        if props.contains_key("dry_run") && t.name != "frame_save" {
                            a["dry_run"] = json!(true)
                        }
                        args::READ.take();
                        let _ = pn_gpu::autorelease(|| call(t.name, a));
                        args::READ.with_borrow(|r| r.contains(*k))
                    });
                    if !met {
                        left.push(format!("{} {op} {k}", t.name))
                    }
                }
            }
        }
        assert_eq!(app.engine.doc.revision(), start, "rehearsals");
        drop(home);
        std::fs::remove_dir_all(out).unwrap();
        // what a rehearsal does not come to: files, the history itself, pictures that are not there, the clipboard of nodes and of gaps
        const BY_HAND: &[&str] = &[
            "history undo count", "history redo count", "history jump index", "history undo state", "history redo actor", "history redo state", "history jump state", "subtitle import_srt offset", "subtitle import_srt track", "subtitle import_srt encoding", "subtitle export_srt path", "subtitle export_srt track", "subtitle export_srt overwrite",
            "grade cdl_export clips", "grade cdl_export path", "grade cdl_export overwrite", "grade amf_export clip", "grade amf_export path", "grade amf_export overwrite", "grade amf_import project", "grade match strength", "grade save name", "grade save album", "grade save memory", "grade load memory", "grade save at",
            "grade saved_remove path", "audio_measure loudness history", "audio_measure silence threshold", "audio_measure silence min_silence", "lut import paths",
            "bin_file export bin", "bin_file export path", "bin_file export overwrite", "snapshot branch id", "snapshot branch path", "snapshot branch overwrite", "review export path", "review export overwrite", "review publish path", "review publish embed",
            "review publish password", "review publish title", "review publish about", "review publish language", "review publish overwrite", "gap paste ripple_tracks", "multicam auto_group sound", "multicam add_angle name", "multicam add_angle names", "lut remove paths", "lut restore paths", "lut export clip", "lut export path", "lut export size", "lut export shaper", "lut export space", "lut export overwrite", "lut convert lut", "lut convert path", "lut convert overwrite",
            "grade chart clip", "grade chart chart", "grade chart at", "grade chart quad", "grade chart patches", "grade chart columns", "grade chart white", "grade chart display", 
            "color_manage register def", "color_manage unregister space", "color_manage adopt space", "color_manage keep space",
        ];
        // read by a person, and called in the tests that are named (a blank at the end: everything that begins so): sound and devices, files, what
        // needs more arguments at once than are tried here
        const READ: &[&str] = &[
            // reads_sound.rs; b_field.rs (recordings of sound fields)
            // b_mix.rs (the sound isolation of the system; a file with beds and objects)
            "audio_process separate ", "audio_bus objects ",
            // voices_made.rs: what is said or changed is a recording of its own, which a rehearsal does not write; the word of people is written down and
            // taken back by the person at this Mac only, never by the agent of this test
            "audio_process tts ", "audio_process convert ", "audio_process consent ", "audio_process consent_remove ",
            "audio_process remove_silence ", "audio_process field_mix ", "audio_process fit_music ", "audio_process beats mark", "audio_automation write held", "audio_automation draw v0", "audio_automation draw v1", "audio_automation mode follow_edits", "audio_automation follow ",
            "audio_record start ", "audio_units preset number", "audio_units window ", "audio_units keep ", "sound_library ",
            // b_vst3.rs (VST3 plug-ins that tools/qa/vst3_plugins.py builds)
            "audio_units scan ", "audio_units notes ",
            // b_ofx.rs (plug-ins of other makers, in helpers)
            "openfx ",
            // b_models.rs (a package that is written, and one in the place of another)
            "model write ", "model install overwrite",
            // b_others_providers.rs (the person's alone; a provider that is on this Mac)
            "model provider_", "model generate ",
            // b_sound_layers.rs, b_spectral.rs (clips of sound, layers, samples)
            "fade batch ", "audio_process repair_samples ", "audio_record layer ", "audio_record promote ", "audio_measure spectrum size",
            // b_three.rs (files of things in space)
            "comp import_3d ", "comp export_camera ",
            // keys.rs, ripple_grade.rs (a place, and a curve that is named beside it, too)
            "keyframe ease at",
            // sa_core.rs
            "diff ",
            // reads_comp.rs
            // b_comp.rs (a program in the library; layers, mattes and lenses, which need files and lines)
            "comp script_save ", "comp crypto at", "comp pick ", "comp calibrate ",
            "keyframe smooth path", "comp connect port", "comp connect out", "comp disconnect port", "comp insert port", "comp shape_add ", "comp shape_set ", "comp shape_remove ", "comp macro_save ", "comp macro_add pos",
            // b_edit.rs (what is different between two timelines; a list on disk; fields of one's own)
            "timeline merge changes", "timeline guides guides", "media_table export ", "media_table import ", "media_table define ", "keyframe policy target",
            // reads_text.rs, story_words.rs (what is said needs a transcript)
            "transition replace ", "transition copy edge", "transition preset_save ", "transition preset_apply ", "title template_save ", "title template_apply ", "subtitle from_speech ",
            // b_titles.rs (files of templates)
            "title template_update ", "title template_import ",
            // b_web.rs (an OGraf template on the disk, and its helper: its fields and actions are checked against it, after it was read)
            "title add fields", "title add actions",
            // b_formulas.rs, b_title_data.rs (formulas that are rehearsed, MIDI files, tables)
            "keyframe expression check", "keyframe modifier ", "title from_csv ", "title from_clips ", "title data_update path", "title data_update encoding",
            // b_plug.rs, b_comp_template.rs (plug-ins and templates that are there, compositions with inputs)
            "fx add follow", "fx add overwrite", "fx add password", "fx add media", "fx review ", "transition set template", "transition set media", "transition add template", "transition add media", "comp template_save ",
            // b_vision3.rs (marks of a frame, a surface that is followed)
            "fx stamp ", "fx graphic source",
            // (a program from elsewhere, reviewed by the person)
            "comp review ",
            // reads_rest.rs, story_kit.rs, story_words.rs, story_shots.rs, speech.rs, recipes.rs, look.rs (footage, speech, files, the window)
            "assemble ", "privacy ", "qc ", "recipe ", "variant ", "collab ", "transcribe ", "transcript ", "diagnostics ", "frame_get clip ", "frame_get pixel ", "grade pick_", "media_set bin_auto ", "history revert ",
            "history log ", "history export_log ",
            // b_replay.rs in pn-views (the person's alone: it refuses an agent whatever it is given)
            "history replay ",
            // b_color_sizing.rs, b_color_mattes.rs (a preset that is kept; a node that is made with a matte)
            // b_surfaces.rs, b_hooks.rs, b_scripts.rs, b_capture.rs, b_outside.rs in pn-views (switched off, or not of a person, they refuse before they read)
            "device ", "hook review ", "hook stop ", "script ", "remote ", "capture ",
            // b_chat.rs, src/tests/chat.rs of pounce (the person's alone: it refuses before it reads)
            "chat ",
            "sizing save ", "sizing preset_remove name", "grade_node add channel", "grade_node add offset", "grade_node add invert",
            // b_trace.rs (two timelines)
            "grade trace ",
            // b_lens.rs (footage with long lines), b_retime.rs (markers of a clip, a ramp)
            "lens ", "speed ramp jump",
            // b_vfx.rs
            "vfx ", "speed stretch ripple_tracks",
            // b_comp_io.rs (a composition with a saver that has a file)
            "comp write ",
            "subtitle merge rules", "subtitle snap within", "subtitle translate ", "subtitle clip_style ", "subtitle export ", "subtitle shift ripple",
            // b_align.rs (three pictures at least, spread across or up and down)
            "edit distribute_frame ",
            // b_hdr.rs (movies and files of dynamic HDR metadata)
            "color_manage hdr10plus ", "color_manage hdrvivid ",
            // b_doors.rs (a document of Dolby Vision metadata)
            "color_manage dolby ",
            // usd_scene.rs (variants of a USD file, a scene that is written)
            "comp variants ", "comp export_3d ",
            // b_masters.rs (a package with keys, a certificate of a device and one's own, comments that others see, Macs that share a folder: what writes outside of the project is told, not rehearsed)
            "deliver kdm ", "deliver node_add ", "deliver dispatch ", "deliver recall ", "deliver retry ", "review sync ",
            // beat_speed.rs (music with a beat)
            "speed beats ",
            // music_key.rs (music that is in a key)
            "audio_process key ",
            // cover.rs (a film with pictures)
            "cover make name", "cover make open", "cover find mark", "cover find name",
            // b_midi.rs (keys of the sampler, which play sounds that have a key)
            "audio_record pad group", "audio_record hit note", "audio_record hit velocity",
        ];
        left.retain(|l| !BY_HAND.contains(&l.as_str()) && !READ.iter().any(|r| if r.ends_with([' ', '_']) { l.starts_with(r) } else { l == r }));
        assert!(left.is_empty(), "{n} rows; not looked at: {} {left:#?}", left.len());
    }
}
