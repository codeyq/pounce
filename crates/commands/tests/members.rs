//! No silent coercion, below the arguments: members of free objects, arguments of several types, the own properties of objects, the ducker's
//! source. What cannot be meant is refused, what is brought into a range is told, and what is taken is what was given.
use pn_base::*;
use pn_commands::{App, Ctx, tools};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn at(n: i64) -> Time {
    R.from_frame(n)
}
/// One of every object that has properties, and ids that the cases name.
fn app() -> Arc<App> {
    let mut p = Project { name: "members".into(), default_w: 64, default_h: 36, next_id: 500, ..Default::default() };
    let v = VideoStream { codec: "h264".into(), width: 64, height: 36, rate: R, frames: 500, duration: at(500), par: 1.0, ..Default::default() };
    let a = AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, ..Default::default() };
    for (id, n) in [(1, "take.mov"), (2, "take two.mov")] {
        let info = MediaInfo { duration: at(500), video: vec![v.clone()], audio: vec![a.clone()], ..Default::default() };
        p.media.insert(id, Arc::new(MediaItem { id, name: n.into(), path: format!("/no/{n}"), info, ..Default::default() }));
    }
    p.bins.push(Bin { id: 3, name: "Bin".into(), ..Default::default() });
    let clip = |id, start: i64, kind, media| Clip { id, kind, media, start: at(start), dur: at(50), src_in: at(if media > 0 { 100 } else { 0 }), key_origin: at(start), ..Default::default() };
    let mut graded = clip(10, 0, ClipKind::Media, 1);
    graded.grade = Some(Arc::new(Grade { nodes: vec![Node { id: 30, windows: vec![Window { id: 31, ..Default::default() }], ..Default::default() }, Node { id: 33, kind: NodeType::Transform, inputs: vec![30], ..Default::default() }], output: 33, ..Default::default() }));
    graded.fx.push(Effect::new(32, "gaussian_blur"));
    let mut next = clip(11, 50, ClipKind::Media, 1);
    next.head = Some(Transition { kind: "cross_dissolve".into(), dur: at(10), align: 0.5, ..Default::default() });
    let mut title = clip(12, 100, ClipKind::Title, 0);
    title.generator = "basic".into();
    title.gen_params.set_text("text", "T");
    let mut gen_ = clip(13, 150, ClipKind::Generator, 0);
    gen_.generator = "solid".into();
    let track = |id, kind, clips: Vec<Clip>| Arc::new(Track { id, kind, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() });
    let q = Sequence {
        id: 100,
        name: "T".into(),
        rate: R,
        width: 64,
        height: 36,
        video: vec![track(20, TrackKind::Video, vec![graded, next, title, gen_])],
        audio: vec![track(21, TrackKind::Audio, vec![clip(14, 0, ClipKind::Media, 1)]), track(22, TrackKind::Audio, vec![])],
        subs: vec![track(23, TrackKind::Subtitle, vec![])],
        markers: vec![Marker { id: 40, t: at(5), name: "m".into(), ..Default::default() }],
        ..Default::default()
    };
    p.active_sequence = 100;
    p.sequences.insert(100, Arc::new(q));
    pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
    App::new(Engine::with(Document::new(p)))
}
fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
}
/// Said: what was brought into a range, or a warning.
fn told(o: &Value) -> bool {
    [&o["clamped"], &o["warnings"]].iter().any(|v| v.as_array().is_some_and(|l| !l.is_empty()) || **v == json!(true))
}
/// What a member can be.
enum Is {
    /// From, to; a value of the range.
    Num(f64, f64),
    Switch,
    /// Words, one of which is good.
    Word(&'static str),
    Text(&'static str),
    Moment,
    Size,
    Rate,
    /// A value that is good, and some that are not.
    Other(Value, Vec<Value>),
}
use Is::*;
impl Is {
    fn good(&self) -> Value {
        match self {
            Num(lo, hi) => json!(if *lo <= 1.0 && *hi >= 1.0 { 1.0 } else { (lo + hi) / 2.0 }),
            Switch => json!(true),
            Word(w) | Text(w) => json!(w),
            Moment => json!("1s"),
            Size => json!([128, 72]),
            Rate => json!("25"),
            Other(v, _) => v.clone(),
        }
    }
    /// Never taken.
    fn wrong(&self) -> Vec<Value> {
        let one = match self {
            Num(..) => vec![json!(true), json!(false), json!("abc"), json!([1, 2]), json!("")],
            Switch => vec![json!(1), json!(0), json!("maybe"), json!([true]), json!(1.5)],
            Word(_) => vec![json!("no such word"), json!(7), json!(true), json!(["a"]), json!("")],
            // (a number is text where arguments are: "5")
            Text(_) => vec![json!(true), json!([1])],
            Moment => vec![json!(true), json!("soon"), json!([1, 2])],
            Size => vec![json!(true), json!("x"), json!(5), json!([1]), json!([1, 2, 3]), json!(["a", "b"]), json!([0, 0]), json!([1000000, 10])],
            Rate => vec![json!(true), json!("fast"), json!([25, 1]), json!("0"), json!(-25)],
            Other(_, bad) => return bad.clone(),
        };
        one.into_iter().chain([json!({"no": 1})]).collect()
    }
    /// Refused or told.
    fn outside(&self) -> Vec<Value> {
        match self {
            Num(lo, hi) => [lo - (hi - lo).max(1.0), hi + (hi - lo).max(1.0)].iter().map(|x| json!(x)).collect(),
            _ => vec![],
        }
    }
}
struct Of {
    tool: &'static str,
    arg: &'static str,
    /// The other arguments.
    base: Value,
    /// Members that have to be there besides the one in question. An array: the argument is a list of such objects.
    with: Value,
    members: Vec<(&'static str, Is)>,
}
fn cases() -> Vec<Of> {
    let of = |tool, arg, base, with, members| Of { tool, arg, base, with, members };
    let fx = |m: Vec<(&'static str, Is)>| m;
    vec![
        of("project_settings", "values", json!({"op": "set", "timeline": "timeline:100", "dry_run": true}), json!({}), vec![
            ("name", Text("x")), ("notes", Text("x")), ("rate", Rate), ("size", Size), ("timeline_rate", Rate), ("timeline_size", Size), ("drop_frame", Other(json!(false), vec![json!(1), json!("yes"), json!([true])])),
            ("sample_rate", Other(json!(48000), vec![json!(true), json!("abc"), json!(1), json!([48000]), json!({})])), ("timeline_sample_rate", Other(json!(48000), vec![json!(true), json!("abc"), json!(1)])),
            ("pixel_aspect", Other(json!("4:3"), vec![json!(9), json!("9:1"), json!("wide"), json!(0), json!(true), json!([1])])),
            ("timeline_pixel_aspect", Other(json!("4:3"), vec![json!(9), json!("9:1"), json!("wide"), json!(0), json!(true), json!([1])])),
            ("monitoring", Other(json!({"loudness_lufs": -23}), vec![json!(5), json!(true), json!({"x": 1}), json!({"loudness_lufs": "loud"}), json!({"loudness_lufs": true}), json!([1])])),
            ("lut_dirs", Other(json!([]), vec![json!("/a"), json!(5), json!([5]), json!(true), json!({})])),
            ("start_timecode", Other(json!("01:00:00:00"), vec![json!(true), json!(5), json!("x"), json!("99:99:99:99"), json!("00:00:00:25"), json!([1]), json!("-01:00:00:00")])),
        ]),
        of("color_manage", "values", json!({"op": "set", "dry_run": true}), json!({}), vec![
            ("working", Word("acescg")), ("output", Word("rec709")), ("peak_nits", Num(48.0, 10000.0)), ("paper_white", Num(48.0, 1000.0)), ("drt", Word("pounce")), ("default", Word("managed")),
            ("science", Word("aces")), ("aces_output", Word("rec709")), ("gamut_limit", Word("p3")), ("white", Word("d60")), ("sdr_to_hdr", Word("expand")), ("hdr_to_sdr", Word("bt2408")), ("gamut_compress", Switch),
            ("broadcast_safe", Word("nominal")), ("broadcast_show", Switch),
        ]),
        of("grade_node", "values", json!({"op": "set", "clip": "clip:10", "node": "30", "dry_run": true}), json!({}), vec![
            ("label", Text("x")), ("enabled", Switch), ("lut", Other(json!(""), vec![json!("no such look"), json!(5), json!(true), json!(["a"])])), ("lut_mix", Num(0.0, 1.0)), ("pos", Other(json!([1, 2]), vec![json!(true), json!(1), json!([1]), json!([1, 2, 3]), json!(["a", 1]), json!({})])),
            ("exposure", Num(-20.0, 20.0)), ("saturation", Num(-100.0, 700.0)),
        ]),
        of("grade_node", "positions", json!({"op": "move", "clip": "clip:10", "dry_run": true}), json!({}), vec![("30", Other(json!([1, 2]), vec![json!(true), json!(1), json!([1]), json!([1, 2, 3]), json!(["a", 1]), json!("x"), json!({})]))]),
        of("place", "source", json!({"mode": "append", "dry_run": true}), json!({"media": "media:1"}), vec![
            ("media", Other(json!("media:1"), vec![json!(true), json!("media:99"), json!("take"), json!([1]), json!({})])), ("in", Moment), ("out", Moment), ("duration", Moment), ("dur", Moment), ("video", Other(json!(true), vec![json!(1), json!("no"), json!("maybe"), json!([false])])),
            ("audio", Switch), ("speed", Num(limits::SPEED[0], limits::SPEED[1])), ("stream", Other(json!(0), vec![json!(-1), json!(true), json!("x"), json!(1.5)])), ("name", Text("x")), ("kind", Word("media")),
            ("text", Other(Value::Null, vec![json!("for a title")])), ("preset", Other(Value::Null, vec![json!("basic")])), ("generator", Other(Value::Null, vec![json!("solid")])), ("params", Other(Value::Null, vec![json!({"size": 5})])),
        ]),
        of("place", "source", json!({"mode": "append", "dry_run": true}), json!({"kind": "title", "duration": "2s"}), vec![
            ("text", Text("x")), ("preset", Word("basic")), ("params", Other(json!({"size": 50}), vec![json!(5), json!([1]), json!({"size": true}), json!({"size": "big"}), json!({"align": 1}), json!({"no_such": 1})])), ("media", Other(Value::Null, vec![json!("media:1")])),
        ]),
        of("place", "source", json!({"mode": "append", "dry_run": true}), json!({"kind": "generator", "generator": "solid", "duration": "2s"}), vec![("generator", Word("solid")), ("params", Other(json!({"color": "#ff0000"}), vec![json!({"color": true}), json!({"color": "red"}), json!(5)]))]),
        of("place", "sources", json!({"mode": "append", "dry_run": true}), json!([{"media": "media:1"}]), vec![("speed", Num(limits::SPEED[0], limits::SPEED[1])), ("video", Switch), ("in", Moment)]),
        of("place", "range", json!({"source": {"media": "media:1", "in": "0f", "out": "25f"}, "mode": "overwrite", "dry_run": true}), json!({}), vec![("in", Moment), ("out", Moment), ("sound_in", Other(json!("10f"), vec![json!(true), json!("soon"), json!([1, 2]), json!({"no": 1})])), ("sound_out", Moment)]),
        of("timeline", "values", json!({"op": "settings", "dry_run": true}), json!({}), vec![
            ("rate", Rate), ("size", Size), ("scaling", Word("fill")), ("output", Other(json!("pq"), vec![json!("no such space"), json!(7), json!(true), json!(["a"])])), ("peak_nits", Num(48.0, 10000.0)), ("loudness_lufs", Num(-60.0, 0.0)), ("true_peak", Num(-24.0, 0.0)), ("drop_frame", Other(json!(false), vec![json!(1), json!("yes"), json!([true])])),
            ("sample_rate", Other(json!("48000"), vec![json!(true), json!("abc"), json!(1), json!([48000]), json!({})])), ("start_timecode", Other(json!("01:00:00:00"), vec![json!(true), json!(5), json!("x"), json!("99:99:99:99"), json!([1])])),
        ]),
        of("track", "values", json!({"op": "set", "track": "V1", "dry_run": true}), json!({}), vec![
            ("name", Text("x")), ("muted", Switch), ("hidden", Switch), ("solo", Switch), ("locked", Switch), ("sync_lock", Switch), ("target", Switch), ("height", Num(0.0, 400.0)), ("label", Word("blue")),
        ]),
        of("speed", "points", json!({"op": "points", "clips": ["clip:10"], "dry_run": true}), json!([{"t": 0, "src": 0}, {"t": 1, "src": 1}]), vec![("t", Other(json!(0), vec![json!(true), json!("x"), json!([0]), json!(1e9)])), ("src", Other(json!(0), vec![json!(true), json!("x"), json!(1e9)])), ("interp", Word("linear"))]),
        of("library", "values", json!({"op": "save", "type": "fx:gaussian_blur", "name": "x"}), json!({}), vec![("radius", Num(0.0, 500.0)), ("axis", Word("both"))]),
        of("media_set", "values", json!({"op": "set", "ids": ["media:1"], "dry_run": true}), json!({}), vec![
            ("name", Text("x")), ("notes", Text("x")), ("proxy_path", Text("")), ("label", Word("blue")), ("rating", Other(json!(3), vec![json!(9), json!(-2), json!(true), json!("x"), json!(1.5), json!([1])])),
            ("keywords", Other(json!(["a"]), vec![json!("a"), json!([5]), json!([true]), json!({}), json!(5)])), ("color_space", Other(json!("rec709"), vec![json!("no such space"), json!(7), json!(true), json!(["a"])])), ("range", Word("full")), ("exposure", Num(-8.0, 8.0)),
        ]),
        of("keyframe", "edits", json!({"op": "edit", "dry_run": true}), json!([{"target": "clip:10", "param": "opacity", "at": "1s", "v": 50, "add": true}]), vec![
            ("v", Other(json!(50), vec![json!(true), json!("x"), json!([1, 2]), json!({})])), ("at", Moment), ("to", Moment), ("interp", Word("hold")), ("ease", Other(json!([0, 0, 1, 1]), vec![json!([0, 1]), json!(["a", 0, 1, 1]), json!(5), json!(true)])),
            ("enabled", Switch), ("handles", Other(json!({"out": 1, "in": -1}), vec![json!(true), json!("x"), json!([1]), json!({"no": 1})])), ("remove", Other(json!(false), vec![json!(1), json!("yes")])), ("copy", Other(json!(false), vec![json!(1), json!("yes")])), ("add", Other(json!(true), vec![json!(1), json!("yes")])), ("param", Word("opacity")),
        ]),
        of("keyframe", "params", json!({"op": "modifier", "target": "clip:10", "param": "opacity", "type": "shake", "dry_run": true}), json!({}), vec![("speed", Num(0.0, 1000.0)), ("smooth", Num(0.0, 1.0))]),
        of("title", "mapping", json!({"op": "from_clips", "clips": ["clip:10"], "dry_run": true}), json!({"text": "x"}), vec![("text", Text("{clip}")), ("size", Other(json!("50"), vec![json!(true), json!([1]), json!("big"), json!({})])), ("name", Text("x"))]),
        of("fx", "values", json!({"op": "add", "target": "clip:10", "type": "gaussian_blur", "dry_run": true}), json!({}), fx(vec![("radius", Num(0.0, 500.0)), ("axis", Word("both"))])),
        of("transition", "values", json!({"op": "set", "clips": ["clip:11"], "type": "dip_to_color", "dur": "10f", "dry_run": true}), json!({}), vec![("color", Other(json!("#000000"), vec![json!(true), json!("black"), json!(5), json!([1, "a", 1])]))]),
        of("title", "values", json!({"op": "set", "clips": ["clip:12"], "dry_run": true}), json!({}), vec![("size", Num(1.0, 2000.0)), ("align", Word("left")), ("shadow", Switch), ("color", Other(json!("#ffffff"), vec![json!(true), json!("white"), json!(5)]))]),
        of("subtitle", "values", json!({"op": "style", "track": "S1", "dry_run": true}), json!({}), vec![("size", Num(1.0, 2000.0)), ("align", Word("left"))]),
        of("subtitle", "items", json!({"op": "add_many", "track": "S1", "dry_run": true}), json!([{"text": "x", "start": 1, "end": 2}]), vec![("text", Text("x")), ("start", Other(json!(1), vec![json!(true), json!("x"), json!(-1), json!([1]), json!(5)])), ("end", Other(json!(2), vec![json!(true), json!("x"), json!(0), json!(1e9)]))]),
        of("render", "settings", json!({"op": "add", "start": false, "dry_run": true}), json!({"kind": "audio_only", "audio": "pcm24"}), vec![
            ("kind", Word("audio_only")), ("audio", Word("pcm16")), ("width", Other(json!(64), vec![json!(true), json!("x"), json!(-5), json!(1e9), json!([64])])), ("burn_timecode", Switch), ("sample_rate", Other(json!(48000), vec![json!(true), json!("x"), json!(-1), json!(5)])), ("color_space", Other(json!("rec709"), vec![json!("no such space"), json!(7), json!(true), json!(["a"])])), ("rate", Other(json!("25"), vec![json!(true), json!("fast"), json!([25]), json!("0")])),
        ]),
        of("render", "values", json!({"op": "set", "job": "job:0", "dry_run": true}), json!({}), vec![("codec", Word("h264")), ("burn_timecode", Switch), ("loudness_lufs", Num(-70.0, 0.0)), ("file_name", Text("x"))]),
        of("gap", "source", json!({"op": "fill", "gaps": ["V1@150f"], "dry_run": true}), json!({"media": "media:1"}), vec![("in", Moment), ("video", Switch)]),
        of("replace", "source", json!({"op": "clip", "clip": "clip:10", "dry_run": true}), json!({"media": "media:2"}), vec![("in", Moment), ("audio", Switch)]),
        of("audio_bus", "values", json!({"op": "set", "bus": "B1", "dry_run": true}), json!({}), vec![("name", Text("x")), ("muted", Switch), ("solo", Switch), ("label", Word("blue"))]),
        of("comp", "values", json!({"op": "set", "comp": "C", "dry_run": true}), json!({}), vec![("name", Text("x")), ("light", Word("auto")), ("bin", Other(json!("bin:3"), vec![json!(true), json!([1]), json!({})]))]),
        of("comp", "positions", json!({"op": "move", "comp": "C", "dry_run": true}), json!({}), vec![]),
        of("generator", "values", json!({"op": "add", "type": "callout.arrow", "at": "8s", "dry_run": true}), json!({}), vec![]),
        of("mask", "values", json!({"op": "place", "target": "fx:32", "dry_run": true}), json!({}), vec![("track_rotation", Num(-36000.0, 36000.0)), ("track_pos", Other(json!([0.1, 0.1]), vec![json!(true), json!("x"), json!([1, 2, 3]), json!({"no": 1})]))]),
        of("media_location", "values", json!({"op": "set", "dry_run": true}), json!({}), vec!["media", "proxies", "stills", "renders", "cache"].into_iter().map(|k| (k, Other(json!("Folder"), vec![json!(5), json!(true), json!(["a"]), json!({}), json!("../x")]))).collect()),
        of("pan_zoom", "start", json!({"op": "set", "clips": ["clip:10"], "end": {"zoom": 1.2}, "dry_run": true}), json!({"zoom": 1.5}), part()),
        of("pan_zoom", "end", json!({"op": "set", "clips": ["clip:10"], "start": {"zoom": 1.2}, "dry_run": true}), json!({"zoom": 1.5}), part()),
        of("render_preset", "values", json!({"op": "save", "name": "x", "replace": true}), json!({}), vec![("codec", Word("h264")), ("burn_timecode", Switch), ("loudness_lufs", Num(-70.0, 0.0)), ("file_name", Text("x"))]),
        of("subtitle", "rules", json!({"op": "check", "track": "S1"}), json!({}), vec![
            ("max_chars", Other(json!(20), vec![json!(true), json!("x"), json!(-1), json!(0), json!([1])])), ("max_lines", Other(json!(2), vec![json!(true), json!("x"), json!(-1), json!(0)])), ("wide", Other(json!(true), vec![json!(1), json!("no"), json!([true])])),
            ("min_dur", Other(json!(1), vec![json!(true), json!("x"), json!(-1)])), ("max_dur", Other(json!(6), vec![json!(true), json!("x"), json!(-1)])),
        ]),
        of("title", "runs", json!({"op": "set", "clips": ["clip:12"], "dry_run": true}), json!([{"from": 0, "to": 1}]), vec![
            ("italic", Other(json!(true), vec![json!(1), json!("maybe"), json!([true])])), ("size", Other(json!(1.5), vec![json!(true), json!("big"), json!(-1), json!(0)])), ("color", Other(json!("#ff0000"), vec![json!(true), json!("no colour"), json!(5), json!([1])])),
            ("weight", Other(json!(700), vec![json!(true), json!("x"), json!([1])])), ("from", Other(json!(0), vec![json!(true), json!("x"), json!(-1), json!(5)])),
        ]),
        of("recipe", "params", json!({"op": "start", "id": "social_versions"}), json!({}), vec![("timeline", Text("timeline:100")), ("secs", Other(json!(30), vec![json!(true), json!("x"), json!([1]), json!(1), json!(1e9)])), ("reframe", Other(json!(false), vec![json!("maybe"), json!([true]), json!({})]))]),
        of("recipe", "recipe", json!({"op": "save", "overwrite": true}), json!({"recipe": 1, "id": "mine", "version": "1.0", "name": {"en": "Mine"}, "about": {"en": "Mine"}, "steps": [{"id": "a", "tool": "app_info", "args": {}}]}), vec![
            ("id", Other(json!("mine"), vec![json!(true), json!(5), json!([1])])), ("params", Other(json!([]), vec![json!(5), json!(true), json!([{"no_such": 1}])])), ("steps", Other(json!([{"id": "a", "tool": "app_info", "args": {}}]), vec![json!(5), json!([{"no_such": 1}]), json!([5])])),
        ]),
        of("macro", "values", json!({"op": "run", "name": "members", "dry_run": true}), json!({}), vec![("at", Moment)]),
    ]
}
fn part() -> Vec<(&'static str, Is)> {
    let place = || Other(json!("50%"), vec![json!(true), json!("middle"), json!([1]), json!({})]);
    vec![("zoom", Other(json!(2), vec![json!(true), json!("x"), json!(0), json!(1000), json!([1])])), ("cx", place()), ("cy", place())]
}
/// Free objects that are no case: why.
const EXEMPT: &[(&str, &str)] = &[
    // the arguments of another command, which checks them
    ("command_run", "args"),
    ("batch", "ops"),
    // own_properties_keep_what_they_are_given, and the parameters in agent_use3
    ("param_set", "values"),
    // of the window and of the person's settings: their tests are in pn-views
    ("ui_control", "values"),
    ("prefs", "values"),
    // the settings of render, which has a case: variant gives them on with its size
    ("variant", "settings"),
    ("vfx", "settings"),
    // any word is the name of a field (the_fields_of_media_are_texts)
    ("variables", "values"),
    // it comes from compare and is held by its hashes: one that was changed is refused (a_difference_that_is_applied_gives_the_other_state)
    ("diff", "patch"),
    // clips of two timelines, which the command looks for (b_trace)
    ("grade", "choose"),
    // any word is a term (captions_are_translated_by_the_caller)
    ("subtitle", "glossary"),
    // a preset of an ingest checks its own words and kinds (b_ingest)
    ("media_manage", "values"),
    // any word is the name of a loader of a template; which are, and which media are there, is in b_comp_template
    ("fx", "media"),
    ("transition", "media"),
    // the keys of conflicts, which are there or not: b_collab.rs and b_sharing.rs
    ("project", "resolve"),
    ("collab", "resolve"),
    // of the tool that the control runs, which checks them when it does (a_control_is_no_way_round); of an intent (intents_do_what_they_say); what a script finds
    ("device", "args"),
    ("script", "args"),
    // any word is the name of a person
    ("media_analyze", "names"),
    // parameters of nodes, and words of its own (b_photo: values_are_checked)
    ("photo", "values"),
    // the same for what a camera on a cable takes (b_probe_tethered: what_cannot_be_done_says_why)
    ("capture", "preset"),
    // any word is the name of a field of the template, which the command looks for; what each is the template says (b_web: fields_are_parameters_with_keyframes_and_undo)
    ("title", "fields"),
    // members of actions of graphics, each of a type, and nothing else (b_web: actions_are_when_it_comes_goes_and_does_what_it_offers)
    ("title", "actions"),
    // what the window tells the assistant of itself: four kinds that count and no others, and the person alone says it (chat `names_of_the_project_stay_data`)
    ("chat", "about"),
    // the paths that are copied, and no others (photo_choose: a_card_is_copied_with_its_stars)
    ("photo", "ratings"),
];
fn free(p: &Value) -> bool {
    let open = |v: &Value| v["type"] == "object" && v["properties"].is_null();
    open(p) || open(&p["items"]) || [&p["anyOf"], &p["items"]["anyOf"]].iter().any(|l| l.as_array().into_iter().flatten().any(open))
}
#[test]
fn every_free_object_is_a_case() {
    let there: BTreeSet<(String, String)> = tools::all().iter().flat_map(|t| t.input_schema()["properties"].as_object().unwrap().iter().filter(|(_, p)| free(p)).map(|(k, _)| (t.name.to_string(), k.clone())).collect::<Vec<_>>()).collect();
    let mine: BTreeSet<(String, String)> = cases().iter().map(|c| (c.tool.into(), c.arg.into())).chain(EXEMPT.iter().map(|x| (x.0.into(), x.1.into()))).chain(pn_commands::MEMBERS.iter().map(|x| (x.0.into(), x.1.into()))).collect();
    assert_eq!(there, mine, "an argument that is a free object needs a case here");
}
#[test]
fn members_of_free_objects_keep_what_they_are_given() {
    let _home = Home::new();
    let app = app();
    run(&app, "edit", json!({"op": "move", "clips": ["clip:13"], "dt": "50f"})).unwrap();
    run(&app, "audio_bus", json!({"op": "add", "name": "B"})).unwrap();
    run(&app, "comp", json!({"op": "create", "name": "C"})).unwrap();
    run(&app, "macro", json!({"op": "set", "name": "members", "params": [{"name": "at", "default": "1s", "about": ""}], "steps": [{"tool": "marker", "args": {"op": "add", "at": "{at}", "name": "x"}}]})).unwrap();
    let (mut bad, mut n) = (vec![], 0);
    for c in cases() {
        let call = |member: &str, v: &Value| {
            let put = |o: &Value| {
                let mut o = o.clone();
                if !member.is_empty() {
                    o[member] = v.clone()
                }
                o
            };
            let mut a = c.base.clone();
            a[c.arg] = match &c.with {
                Value::Array(l) => Value::Array(l.iter().enumerate().map(|(i, o)| if i == 0 { put(o) } else { o.clone() }).collect()),
                o => put(o),
            };
            run(&app, c.tool, a)
        };
        let here = format!("{}.{}", c.tool, c.arg);
        let before = app.project();
        match call("no_such_member", &json!(1)) {
            Ok(o) => bad.push(format!("{here}: an unknown member is taken: {o}")),
            Err(e) => {
                let e = format!("{e:#}");
                if !e.contains("no_such_member") { bad.push(format!("{here}: the refusal does not name the unknown member: {e}")) }
            }
        }
        for (m, is) in &c.members {
            let good = is.good();
            // what is good is taken, or the case would show nothing
            if !good.is_null() && let Err(e) = call(m, &good) {
                bad.push(format!("{here}.{m} = {good} is refused: {e:#}"))
            }
            for v in is.wrong() {
                n += 1;
                match call(m, &v) {
                    Ok(o) => bad.push(format!("{here}.{m} = {v} is taken: {}", o.to_string().chars().take(160).collect::<String>())),
                    Err(e) if format!("{e:#}").len() > 2000 => bad.push(format!("{here}.{m} = {v}: a very long reason")),
                    Err(_) => {}
                }
            }
            for v in is.outside() {
                n += 1;
                if let Ok(o) = call(m, &v).map(|o| (told(&o), o)) && !o.0 {
                    bad.push(format!("{here}.{m} = {v} is taken without a word: {}", o.1.to_string().chars().take(160).collect::<String>()))
                }
            }
        }
        if c.base["dry_run"] == true && *app.project() != *before { bad.push(format!("{here}: a rehearsal or a refusal changed the project")) }
    }
    assert!(n > 500, "{n}");
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.join("\n"));
}
/// Members that are known before the command looks at them: an unknown one, and one of another kind, never gets to it.
#[test]
fn members_are_looked_at_before_the_command() {
    let app = app();
    let list = |t: &str, k: &str| tools::all().iter().find(|d| d.name == t).unwrap().input_schema()["properties"][k]["type"] == "array";
    let mut n = 0;
    for (tool, arg, props) in pn_commands::MEMBERS {
        let call = |o: Value| format!("{:#}", run(&app, tool, json!({*arg: if list(tool, arg) { json!([{}, o]) } else { o }})).map_or_else(|e| format!("{e:#}"), |o| format!("taken: {o}")));
        let at = if list(tool, arg) { format!("{arg}[1]: ") } else { format!("{arg}: ") };
        let e = call(json!({"no_such_member": 1}));
        assert!(e.contains(&at) && e.contains("unknown argument 'no_such_member'"), "{tool}.{arg}: {e}");
        let props = props();
        for (m, p) in props.as_object().unwrap() {
            let kinds: Vec<&str> = match &p["type"] {
                Value::String(s) => vec![s.as_str()],
                Value::Array(l) => l.iter().filter_map(Value::as_str).collect(),
                _ => continue,
            };
            // never one of them, and nothing that could be read as one of them
            let mut wrong = if kinds.contains(&"boolean") { vec![json!(3)] } else { vec![json!(true)] };
            if !kinds.contains(&"object") { wrong.push(json!({"no": 1})) }
            if !kinds.contains(&"string") && !kinds.contains(&"array") { wrong.extend([json!("abc"), json!([1, 2])]) }
            if p["minimum"] == 0 { wrong.push(json!(-1)) }
            for v in wrong {
                let e = call(json!({m: v}));
                assert!(e.contains(&at) && e.contains(&format!("{m}: expected")), "{tool}.{arg}.{m} = {v}: {e}");
                n += 1;
            }
        }
    }
    assert!(n > 100, "{n}");
}
#[test]
fn the_fields_of_media_are_texts() {
    let app = app();
    let set = |v: Value| run(&app, "variables", json!({"op": "fields", "ids": ["media:1"], "values": {"scene": v}, "dry_run": true}));
    assert!(set(json!("12")).is_ok() && set(json!(12)).is_ok());
    for v in [json!(true), json!([1]), json!({"a": 1})] {
        assert!(set(v.clone()).is_err(), "{v}");
    }
}
/// Every parameter that is described in an answer, in whatever part.
fn described(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Object(o) if o.contains_key("id") && o.contains_key("type") && o.contains_key("group") => out.push(v.clone()),
        Value::Object(o) => o.values().for_each(|x| described(x, out)),
        Value::Array(l) => l.iter().for_each(|x| described(x, out)),
        _ => {}
    }
}
/// Every property of every kind of object, its own and its parameters, as `param_get all` lists them.
#[test]
fn own_properties_keep_what_they_are_given() {
    let app = app();
    let (mut bad, mut n) = (vec![], 0);
    // texts that mean something: what does not is refused
    let words = ["rate", "start_timecode", "color_space", "working", "output", "lut", "look", "lut_input", "lut_output", "in_space", "out_space"];
    let (mut open, mut closed) = (0, vec![]);
    let (mut seen, mut met) = (BTreeSet::new(), BTreeSet::new());
    for t in ["clip:10", "clip:12", "clip:13", "clip:14", "media:1", "project", "timeline:100", "track:V1", "track:A1", "master", "marker:40", "bin:3", "transition:11.head", "node:10/30", "node:10/33", "window:31", "fx:32", "title:12", "generator:13", "job:0"] {
        let o = run(&app, "param_get", json!({"target": t, "all": true})).unwrap_or_else(|e| panic!("{t}: {e:#}"));
        let mut list = vec![];
        described(&o, &mut list);
        assert!(!list.is_empty(), "{t}: {}", o.to_string().chars().take(600).collect::<String>());
        for d in &list {
            let (id, ty) = (d["id"].as_str().unwrap(), d["type"].as_str().unwrap());
            // the ducker's source has a test of its own
            // of two sets that have one of that name the first is meant
            if id == "duck_source" || !met.insert((t.to_string(), id.to_string())) {
                continue;
            }
            seen.insert(ty.to_string());
            let set = |v: &Value| run(&app, "param_set", json!({"target": t, "values": {id: v}, "dry_run": true}));
            let k = d["components"].as_array().map_or(1, Vec::len);
            // what it has can be written, or a refusal of something else would show nothing
            let has = d.get("value").filter(|v| !v.is_null()).or(d.get("default")).cloned().unwrap_or_default();
            match set(&has) {
                Ok(o) if told(&o) => bad.push(format!("{t} {id} = {has} is what it has, and something is told: {o}")),
                Ok(_) => open += 1,
                Err(e) => closed.push(format!("{t} {id} = {has}: {}", format!("{e:#}").chars().take(120).collect::<String>())),
            }
            let mut wrong = match ty {
                "str" => vec![json!(true), json!(5), json!([1]), json!({"a": 1})],
                "bool" => vec![json!(1), json!(0), json!("maybe"), json!([true]), json!({"a": 1})],
                "choice" => vec![json!(0), json!(1), json!(true), json!("no such choice"), json!(["a"]), json!("")],
                "color" => vec![json!(true), json!(1), json!("red"), json!([1, "a", 1]), json!([1, 1, 1, 1, 1])],
                _ if k > 1 => vec![json!(true), json!("abc"), json!([1, true]), json!(vec![1; k + 1]), json!({"nothing": 1})],
                _ => vec![json!(true), json!("abc"), json!([1, 2]), json!("5 parsecs"), json!({"x": 1})],
            };
            // (a job keeps the space it was given and does not render with one that is none)
            if words.contains(&id) && (t, id) != ("job:0", "color_space") {
                wrong.push(json!("no such thing"))
            }
            // (a choice between numbers: each of them is itself)
            if ty == "choice" {
                wrong.retain(|v| !d["choices"].as_array().into_iter().flatten().any(|c| v.is_number() && c.as_str() == Some(&v.to_string())))
            }
            for v in wrong {
                n += 1;
                if let Ok(o) = set(&v) {
                    bad.push(format!("{t} {id} ({ty}) = {v} is taken: {}", o.to_string().chars().take(140).collect::<String>()))
                }
            }
            if let (Some(lo), Some(hi), true) = (d["min"].as_f64(), d["max"].as_f64(), matches!(ty, "float" | "int" | "angle" | "vec2" | "vec3" | "vec4")) {
                for x in [lo - (hi - lo).max(1.0), hi + (hi - lo).max(1.0)] {
                    n += 1;
                    let v = if k > 1 { json!(vec![x; k]) } else { json!(x) };
                    if let Ok(o) = set(&v) && !told(&o) {
                        bad.push(format!("{t} {id} = {v} (range {lo} to {hi}) is taken without a word: {}", o.to_string().chars().take(140).collect::<String>()))
                    }
                }
                if ty == "int" {
                    n += 1;
                    let x = lo + 0.5;
                    if let Ok(o) = set(&json!(x)) && !told(&o) {
                        bad.push(format!("{t} {id} = {x}: a fraction of a whole number is taken without a word"))
                    }
                }
            }
        }
    }
    // the own properties are among them
    for (t, id) in [("clip:10", "speed"), ("clip:10", "name"), ("media:1", "rating"), ("timeline:100", "start_timecode"), ("track:V1", "height"), ("marker:40", "time"), ("bin:3", "label"), ("transition:11.head", "align"), ("node:10/30", "lut_mix"), ("window:31", "invert"), ("project", "peak_nits")] {
        assert!(met.contains(&(t.to_string(), id.to_string())), "{t} does not list {id}");
    }
    assert_eq!(seen.iter().map(String::as_str).collect::<Vec<_>>(), ["angle", "bool", "choice", "color", "float", "int", "str", "vec2", "vec3", "vec4"], "types that were met");
    assert!(n > 2000, "{n}");
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.join("\n"));
    // a file is replaced by relinking only
    assert!(open > 300 && closed.len() == 1 && closed[0].starts_with("media:1 path"), "{open} can be written, these cannot:\n{}", closed.join("\n"));
}
/// The source of a ducker is an audio track by its name, not a number, not another kind of track, not the track itself.
#[test]
fn the_source_of_a_ducker_is_a_track_by_its_name() {
    let app = app();
    let set = |v: Value| run(&app, "param_set", json!({"target": "track:A1", "values": {"duck_source": v}}));
    for v in [json!(0), json!(1), json!(7), json!(-1), json!(1.5), json!(true), json!("nope"), json!("A9"), json!("V1"), json!("S1"), json!("A1"), json!(["A2"]), json!({"x": 1}), json!("")] {
        let e = match set(v.clone()) {
            Ok(o) => panic!("{v} is taken: {o}"),
            Err(e) => format!("{e:#}"),
        };
        assert!(e.contains("duck_source") || e.contains("A9") || e.contains("track"), "{v}: {e}");
    }
    set(json!("A2")).unwrap();
    let read = || run(&app, "param_get", json!({"target": "track:A1", "params": ["duck_source"]})).unwrap().to_string();
    assert!(read().contains("\"A2\""), "{}", read());
    // what was read can be written back
    set(json!("A2")).unwrap();
    set(json!("track:A2")).unwrap();
}
/// Arguments of several types take the types they say and nothing else.
/// (tool, argument, the others, good, wrong)
fn several(shape: Value, merge: Value) -> Vec<(&'static str, &'static str, Value, Vec<Value>, Vec<Value>)> {
    let never = || vec![json!(true), json!([1]), json!({"no": 1})];
    let of = |good: Vec<Value>, wrong: Vec<Value>| (good, never().into_iter().chain(wrong).collect::<Vec<_>>());
    let mut out = vec![];
    let mut put = |tool, args: &[&'static str], base: Value, v: (Vec<Value>, Vec<Value>)| out.extend(args.iter().map(|a| (tool, *a, base.clone(), v.0.clone(), v.1.clone())));
    put("crop", &["left", "right", "top", "bottom"], json!({"op": "set", "clips": ["clip:10"], "dry_run": true}), of(vec![json!(5), json!("10%"), json!("5px")], vec![json!("much"), json!("200%"), json!(-5), json!("")]));
    put("transition", &["align"], json!({"op": "set", "clips": ["clip:11"], "dry_run": true}), of(vec![json!("start"), json!("center"), json!("end"), json!(0.25)], vec![json!("middle"), json!(1.5), json!(-1), json!("")]));
    let point = vec![json!([[0, 0]]), json!([5]), json!([[0]]), json!([["a", 1]]), json!([{"p": [0, 0], "no": 1}]), json!("x"), json!(5)];
    put("comp", &["points"], json!({"op": "shape_add", "comp": "C", "node": shape, "shape": "path", "dry_run": true}), of(vec![json!([[0.1, 0.1], [0.9, 0.1], [0.5, 0.9]]), json!([{"p": [0.1, 0.1]}, {"p": [0.9, 0.1]}, {"p": [0.5, 0.9]}])], point.clone()));
    put("mask", &["points"], json!({"op": "add", "target": "fx:32", "shape": "path", "dry_run": true}), of(vec![json!([[0.1, 0.1], [0.9, 0.1], [0.5, 0.9]]), json!([{"p": [0.1, 0.1], "in": [0, 0]}, {"p": [0.9, 0.1]}, {"p": [0.5, 0.9]}])], point.clone()));
    put("generator", &["points"], json!({"op": "add", "type": "shape", "at": "8s", "values": {"type": "path"}, "dry_run": true}), of(vec![json!([[0.1, 0.1], [0.9, 0.1], [0.5, 0.9]]), json!([{"p": [0.1, 0.1]}, {"p": [0.9, 0.1]}, {"p": [0.5, 0.9]}])], point));
    put("comp", &["port"], json!({"op": "connect", "comp": "C", "from": shape, "to": merge, "dry_run": true}), of(vec![json!("fg"), json!(1), json!("1")], vec![json!("no such port"), json!(99), json!(-1), json!("")]));
    put("multicam", &["angle"], json!({"op": "set", "multicam": "M", "enabled": true, "dry_run": true}), of(vec![json!(0), json!(1), json!("1"), json!("one"), json!("Two")], vec![json!(2), json!(-1), json!("three"), json!(0.5)]));
    put("multicam", &["to"], json!({"op": "set", "multicam": "M", "angle": 0, "dry_run": true}), of(vec![json!(1), json!("two")], vec![json!(2), json!(-1), json!("three")]));
    put("multicam", &["sound_angle"], json!({"op": "create", "name": "N", "method": "start", "angles": [{"name": "one", "media": 1}, {"name": "two", "media": 2}], "dry_run": true}), of(vec![json!(1), json!("two")], vec![json!(2), json!(-1), json!("three")]));
    put("title", &["media"], json!({"op": "watermark", "dry_run": true}), of(vec![json!("media:1")], vec![json!("media:99"), json!("nothing"), json!(1.5), json!("")]));
    put("transcript", &["words"], json!({"op": "delete", "dry_run": true}), (vec![json!([0, 1]), json!([0]), json!([[0, 0], [2, 2]])], vec![json!(true), json!({"no": 1}), json!([1, 0]), json!([99]), json!([-1]), json!(["a"]), json!([true]), json!([[0, 1, 2]]), json!("first")]));
    put("transcript", &["before"], json!({"op": "move", "words": [0, 0], "dry_run": true}), of(vec![json!(2), json!("end")], vec![json!(99), json!(-1), json!("start"), json!("")]));
    put("gap", &["source"], json!({"op": "fill", "gaps": ["V1@150f"], "dry_run": true}), of(vec![json!("media:1"), json!({"media": 1})], vec![json!(5), json!("media:99"), json!("nothing"), json!({}), json!("")]));
    put("replace", &["source"], json!({"op": "clip", "clip": "clip:10", "dry_run": true}), of(vec![json!("media:2"), json!({"media": "take two.mov"})], vec![json!(5), json!("media:99"), json!("nothing"), json!({}), json!("")]));
    out
}
/// What the values above are about: a composition with two nodes, a multicam timeline of two angles, and what somebody says.
fn prepared(app: &App) -> (Value, Value) {
    run(app, "edit", json!({"op": "move", "clips": ["clip:13"], "dt": "50f"})).unwrap();
    run(app, "comp", json!({"op": "create", "name": "C"})).unwrap();
    let node = |kind: &str| run(app, "comp", json!({"op": "add", "comp": "C", "kind": kind})).unwrap()["node"].clone();
    let nodes = (node("shape"), node("merge"));
    run(app, "multicam", json!({"op": "create", "name": "M", "method": "start", "angles": [{"name": "one", "media": 1}, {"name": "two", "media": 2}]})).unwrap();
    run(app, "transcript", json!({"op": "import", "id": "media:1", "language": "en", "items": [{"text": "one two three four", "start": 4, "end": 6}]})).unwrap();
    nodes
}
#[test]
fn arguments_of_several_types_take_those() {
    let app = app();
    let mut met = BTreeSet::new();
    for t in tools::all() {
        for (k, p) in t.input_schema()["properties"].as_object().unwrap() {
            if p["type"].is_array() || p["anyOf"].is_array() || p["items"]["anyOf"].is_array() || p["items"]["type"].is_array() {
                met.insert(format!("{}.{k}", t.name));
            }
        }
    }
    // a new one needs its values here (motion_track needs footage: a_plane_is_followed_behind_what_covers_it, in comp_track.rs; render.photos needs photos:
    // photos_are_a_job_of_the_queue and the_new_job_of_an_album_is_one_of_photos, in photo_queue.rs; capture.marks and capture.angles need cameras:
    // marks_of_cameras_that_still_record_become_replays and what_cannot_be_done_is_said, in b_others_replay.rs)
    let (shape, merge) = prepared(&app);
    let mine = several(shape, merge);
    let known: BTreeSet<String> = mine.iter().map(|x| format!("{}.{}", x.0, x.1)).chain(["keyframe.value", "place.source", "place.sources", "motion_track.occluder", "render.photos", "capture.marks", "capture.angles"].map(String::from)).collect();
    assert_eq!(met, known);
    let mut bad = vec![];
    for (tool, arg, base, good, wrong) in &mine {
        let call = |v: &Value| {
            let mut a = base.clone();
            a[*arg] = v.clone();
            run(&app, tool, a)
        };
        for v in good {
            if let Err(e) = call(v) { bad.push(format!("{tool}.{arg} = {v} is refused: {e:#}")) }
        }
        for v in wrong {
            if let Ok(o) = call(v) { bad.push(format!("{tool}.{arg} = {v} is taken: {}", o.to_string().chars().take(160).collect::<String>())) }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    for v in [json!(5), json!(true), json!([1]), json!(""), json!("media:99"), json!("nothing"), json!({})] {
        for (arg, v) in [("source", v.clone()), ("sources", json!([v]))] {
            assert!(run(&app, "place", json!({arg: v, "dry_run": true})).is_err(), "place.{arg} = {v}");
        }
    }
    for good in [json!("media:1"), json!({"media": 1}), json!({"media": "take two.mov"})] {
        run(&app, "place", json!({"source": good, "dry_run": true})).unwrap_or_else(|e| panic!("{good}: {e:#}"));
    }
    let e = format!("{:#}", run(&app, "place", json!({"source": {"media": "take"}, "dry_run": true})).unwrap_err());
    assert!(e.contains("several media") && e.contains("media:2"), "{e}");
    let key = |param: &str, v: Value| run(&app, "keyframe", json!({"op": "add", "target": "clip:10", "param": param, "at": "1s", "value": v, "dry_run": true}));
    for (param, good, wrong) in [
        ("opacity", json!(50), vec![json!(true), json!("x"), json!([1, 2]), json!({"x": 1})]),
        ("position", json!({"x": 5}), vec![json!(true), json!([1, 2, 3]), json!(["a", 1]), json!({"nothing": 1})]),
        ("blend", json!("screen"), vec![json!(5), json!(true), json!("no such"), json!(["screen"])]),
        ("flip_h", json!(true), vec![json!(1), json!("maybe"), json!([true])]),
    ] {
        key(param, good.clone()).unwrap_or_else(|e| panic!("{param} = {good}: {e:#}"));
        for v in wrong {
            assert!(key(param, v.clone()).is_err(), "keyframe.value of {param} = {v}");
        }
    }
    let o = key("opacity", json!(500)).unwrap();
    assert!(told(&o), "{o}");
}
