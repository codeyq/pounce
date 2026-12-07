//! I-5, I-9: what a command stores is what its file may hold. The rules of opening (`pn_model::load::RULES`) one by one: the widest values that
//! commands take are stored and come back as they are, what goes beyond is refused with the object and the range, and nothing changes. Then
//! random calls with wild values: whatever is accepted opens without a repair. (Every edit passes the same gate, `Document::edit`; that each rule
//! is refused there is in crates/model/tests/load.rs. 47,778 and more random calls with everything else around them: `pn-e2e fuzz.commands.long`.)
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::limits;
use pn_model::load::RULES;
use pn_model::serialize::{project_bytes, project_from_str};
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    ids: Ids,
}
#[derive(Copy, Clone)]
struct Ids { seq: Id, v: Id, s: Id, w: Id, media: Id, node: Id, mc: Id }
fn kit() -> Kit {
    let r = FrameRate::new(25, 1);
    let mut p = Project::default();
    let dur = Time::SECOND * 60;
    let video = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1500, duration: dur, par: 1.0, ..Default::default() };
    let audio = AudioStream { sample_rate: 48000, channels: 2, duration: dur, ..Default::default() };
    let info = MediaInfo { duration: dur, video: vec![video], audio: vec![audio], ..Default::default() };
    let media = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), offline: true, info, ..Default::default() });
    let s = edit::new_sequence(&mut p, "one", r, 64, 64, 2, 2).unwrap();
    p.active_sequence = s;
    let src = edit::SourceSpec { media, src_in: Some(Time::SECOND), src_out: Some(Time::SECOND * 5), ..Default::default() };
    let at = |p: &mut Project| edit::place(p, s, &src, edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    let a = at(&mut p);
    let b = at(&mut p);
    let mc = edit::make_multicam(&mut p, &[media, media], &[Time::ZERO, Time::ZERO], "cam", r).unwrap();
    let mc = edit::place(&mut p, s, &edit::SourceSpec { kind: ClipKind::Multicam, sequence: mc, ..Default::default() }, edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0];
    let node = edit::add_node(&mut p, s, a.video[0], NodeType::Corrector, 0, false, false).unwrap();
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    Kit { app, ids: Ids { seq: s, v: a.video[0], s: a.audio[0], w: b.video[0], media, node, mc } }
}
impl Kit {
    fn run(&self, tool: &str, a: Value) -> Result<Value> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
    }
    /// What a file would make of it.
    fn back(&self) -> Result<(), String> {
        let p = self.app.project();
        let text = project_bytes(&p, None).map_err(|e| format!("cannot be saved: {e:#}"))?;
        let q = project_from_str(&text, None).map_err(|e| format!("does not open: {e:#}"))?;
        if q.foreign.repaired() > 0 { return Err(format!("repaired: {}", q.foreign.repairs().join("; "))) }
        if project_bytes(&q, None).unwrap() != text { return Err("comes back as another project".into()) }
        Ok(())
    }
}
fn long(n: usize) -> String { "x".repeat(n) }
type Call = (&'static str, Value);
/// One rule: calls at the limit (accepted), calls beyond it with a word of the reason. Neither: why no command comes near it.
struct Reach { rule: &'static str, inside: Vec<Call>, beyond: Vec<(Call, &'static str)>, why: &'static str }
fn reaches(i: Ids) -> Vec<Reach> {
    let (v, s, w, m, mc) = (format!("clip:{}", i.v), format!("clip:{}", i.s), format!("clip:{}", i.w), format!("media:{}", i.media), format!("clip:{}", i.mc));
    let node = format!("node:{}/{}", i.v, i.node);
    let (name, text) = (long(limits::NAME), long(limits::TEXT));
    let (too_long, too_much) = (long(limits::NAME + 1), long(limits::TEXT + 1));
    let mut out: Vec<Reach> = vec![];
    macro_rules! reach { ($rule:literal, in [$($a:expr),* $(,)?], out [$($b:expr),* $(,)?]) => { out.push(Reach { rule: $rule, inside: vec![$($a),*], beyond: vec![$($b),*], why: "" }) } }
    macro_rules! never { ($rule:literal, $why:literal) => { out.push(Reach { rule: $rule, inside: vec![], beyond: vec![], why: $why }) } }
    never!("file.size", "the size of a file is looked at when it is written, see `a_project_too_large_for_a_file_is_not_written`");
    never!("file.field", "what is written comes from typed values");
    never!("file.twice", "objects are written once");
    never!("file.number", "numbers that are none are refused by every range");
    never!("file.missing", "what is always written is written always");
    never!("file.lost", "a timeline has its rate, a project its timelines");
    never!("timeline.lost", "edits clear links that join nobody (`clip.link`)");
    reach!("color.id", in [
        ("color_manage", json!({"op": "set", "values": {"output": "PQ", "working": "acescct", "drt": "filmic"}})),
        ("color_manage", json!({"op": "input", "ids": [m], "space": "S-Log3"})),
        ("color_manage", json!({"op": "rule_set", "match": "nlog", "lut_input": "nlog"})),
        ("fx", json!({"op": "add", "target": v, "type": "color_space_transform", "values": {"in_space": "nlog", "out_space": "rec709"}})),
        ("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": "auto"}})),
    ], out [
        (("color_manage", json!({"op": "set", "values": {"output": "foo"}})), "unknown color space 'foo'"),
        (("color_manage", json!({"op": "set", "values": {"working": "foo"}})), "unknown color space 'foo'"),
        (("color_manage", json!({"op": "set", "values": {"drt": "foo"}})), "drt must be"),
        (("color_manage", json!({"op": "input", "ids": [m], "space": "foo"})), "unknown color space 'foo'"),
        (("color_manage", json!({"op": "rule_set", "match": "foo", "lut_input": "nlog"})), "'foo'"),
        (("color_manage", json!({"op": "rule_set", "match": "nlog", "lut_input": "foo"})), "unknown color space 'foo'"),
        (("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": "foo"}})), "unknown color space 'foo'"),
        (("fx", json!({"op": "add", "target": v, "type": "color_space_transform", "values": {"in_space": "foo"}})), "the input colour space 'foo' is unknown"),
    ]);
    never!("id.room", "ids are handed out by the project, one after the other");
    never!("id", "ids are handed out by the project; copies get new ones (`no_edit_stores_what_opening_would_repair`)");
    never!("id.next", "the counter is the project's own");
    reach!("text", in [
        ("timeline", json!({"op": "rename", "name": name})),
        ("track", json!({"op": "add", "kind": "video", "name": name})),
        ("marker", json!({"op": "add", "at": "1s", "name": name, "note": text})),
        ("media_set", json!({"op": "set", "ids": [m], "values": {"name": name, "notes": text, "keywords": [name]}})),
        ("media_set", json!({"op": "bin_create", "name": name})),
        ("edit", json!({"op": "rename", "clips": [v], "name": name})),
        ("grade_node", json!({"op": "set", "clip": v, "node": i.node, "values": {"label": name}})),
        ("project_settings", json!({"op": "set", "values": {"name": name, "notes": text}})),
        ("title", json!({"op": "add", "text": text, "at": "20s"})),
        ("subtitle", json!({"op": "add", "text": text, "at": "1s", "dur": "1s"})),
        ("still", json!({"op": "grab", "clip": v, "name": name, "album": name})),
        ("timeline", json!({"op": "create", "name": name})),
    ], out [
        (("timeline", json!({"op": "create", "name": too_long})), "at most 4096"),
        (("timeline", json!({"op": "rename", "name": too_long})), "at most 4096"),
        (("track", json!({"op": "add", "kind": "video", "name": too_long})), "at most 4096"),
        (("track", json!({"op": "set", "track": "V1", "values": {"name": too_long}})), "at most 4096"),
        (("marker", json!({"op": "add", "at": "1s", "name": too_long})), "marker 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx…': its name has 4097 bytes, at most 4096"),
        (("marker", json!({"op": "add", "at": "1s", "note": too_much})), "at most 1048576"),
        (("media_set", json!({"op": "set", "ids": [m], "values": {"name": too_long}})), "at most 4096"),
        (("media_set", json!({"op": "set", "ids": [m], "values": {"notes": too_much}})), "at most 1048576"),
        (("media_set", json!({"op": "set", "ids": [m], "values": {"keywords": [too_long]}})), "at most 4096"),
        (("media_set", json!({"op": "bin_create", "name": too_long})), "at most 4096"),
        (("edit", json!({"op": "rename", "clips": [v], "name": too_long})), "at most 4096"),
        (("grade_node", json!({"op": "set", "clip": v, "node": i.node, "values": {"label": too_long}})), "its label has 4097 bytes, at most 4096"),
        (("project_settings", json!({"op": "set", "values": {"name": too_long}})), "at most 4096"),
        (("param_set", json!({"target": v, "values": {"note": too_much}})), "at most 1048576"),
        (("title", json!({"op": "add", "text": too_much, "at": "30s"})), "more than 1048576"),
        (("grade_group", json!({"op": "add", "clips": [v], "name": too_long})), "at most 4096"),
    ]);
    never!("project.uuid", "an edit does not change the identity (`Session::stamp_edit`)");
    reach!("project.defaults", in [
        ("project_settings", json!({"op": "set", "values": {"size": [16, 16384], "sample_rate": 96000, "rate": "59.94"}})),
        ("param_set", json!({"target": "project", "values": {"size": [17, 8191]}})),
    ], out [
        (("project_settings", json!({"op": "set", "values": {"size": [15, 1080]}})), "16 to 16384"),
        (("project_settings", json!({"op": "set", "values": {"size": [16385, 1080]}})), "16 to 16384"),
        (("project_settings", json!({"op": "set", "values": {"sample_rate": 1}})), "one of"),
        (("project_settings", json!({"op": "set", "values": {"rate": "29.7331"}})), "rate"),
    ]);
    reach!("project.color", in [
        ("color_manage", json!({"op": "set", "values": {"peak_nits": 48, "paper_white": 48}})),
        ("color_manage", json!({"op": "set", "values": {"peak_nits": 10000, "paper_white": 1000}})),
        ("color_manage", json!({"op": "rule_set", "match": "model:x", "mode": "managed", "lut_mix": 0, "look_mix": 1})),
        ("grade", json!({"op": "look", "clips": [v], "lut": "", "mix": 1})),
        ("grade", json!({"op": "look", "clips": [v], "lut": "", "look_mix": 0})),
        ("media_set", json!({"op": "transform", "ids": [m], "mode": "managed", "lut_mix": 1, "look_mix": 0.5})),
    ], out [
        (("color_manage", json!({"op": "set", "values": {"peak_nits": 47.9}})), "48"),
        (("color_manage", json!({"op": "set", "values": {"peak_nits": 10001}})), "10000"),
        (("color_manage", json!({"op": "set", "values": {"paper_white": 1001}})), "1000"),
        (("color_manage", json!({"op": "rule_set", "match": "model:x", "mode": "managed", "lut_mix": 1.01})), "0 to 1"),
        (("color_manage", json!({"op": "rule_set", "match": "model:x", "mode": "managed", "look_mix": -0.01})), "0 to 1"),
        (("grade", json!({"op": "look", "clips": [v], "lut": "", "mix": 2.25})), "0 to 1"),
        (("grade", json!({"op": "look", "clips": [v], "lut": "", "look_mix": -1.25})), "0 to 1"),
        (("grade", json!({"op": "pipeline", "clips": [v], "mode": "managed", "look_mix": 1e30})), "0 to 1"),
        (("lut", json!({"op": "look", "clips": [v], "lut": "", "mix": 4})), "0 to 1"),
        (("media_set", json!({"op": "transform", "ids": [m], "mode": "managed", "lut_mix": 1e30})), "0 to 1"),
    ]);
    reach!("project.active", in [
        ("timeline", json!({"op": "create", "name": "two"})),
        ("timeline", json!({"op": "delete", "timeline": "two"})),
        ("timeline", json!({"op": "delete", "timeline": "one"})),
    ], out []);
    reach!("bin.place", in [
        ("media_set", json!({"op": "bin_create", "name": "outer"})),
        ("media_set", json!({"op": "bin_create", "name": "inner", "parent": "bin:30"})),
        ("media_set", json!({"op": "bin_move", "ids": [m], "bin": "bin:30"})),
    ], out [
        (("media_set", json!({"op": "bin_create", "name": "x", "parent": "bin:999999"})), "999999"),
    ]);
    never!("media.key", "media is filed by the project");
    never!("media.info", "what is found in a file is brought inside the limits when it is added (`load::settle_media`)");
    reach!("media.values", in [
        ("media_set", json!({"op": "set", "ids": [m], "values": {"rating": -1, "exposure": -8}})),
        ("media_set", json!({"op": "set", "ids": [m], "values": {"rating": 5, "exposure": 8}})),
        ("color_manage", json!({"op": "input", "ids": [m], "exposure": 8})),
        ("color_manage", json!({"op": "input", "ids": [m], "exposure": -8})),
    ], out [
        (("param_set", json!({"target": m, "values": {"exposure": 50}})), "-8 and 8"),
        (("media_set", json!({"op": "set", "ids": [m], "values": {"rating": 6}})), "-1"),
        (("media_set", json!({"op": "set", "ids": [m], "values": {"exposure": 8.1}})), "-8 to 8"),
        (("color_manage", json!({"op": "input", "ids": [m], "exposure": 9.3e18})), "-8 to 8"),
        (("color_manage", json!({"op": "input", "ids": [m], "exposure": 4294967296.0})), "-8 to 8"),
    ]);
    reach!("media.limit", in [
        ("media_subclip", json!({"op": "create", "id": m, "in": "1s", "out": "2s", "name": "part"})),
    ], out [
        (("media_subclip", json!({"op": "create", "id": m, "in": "5s", "out": "2s"})), ""),
        (("media_subclip", json!({"op": "create", "id": m, "in": "-9s", "out": "1e300s"})), ""),
    ]);
    reach!("media.transcript", in [
        // what somebody else heard is brought to what words can be, nobody is refused for it
        ("transcript", json!({"op": "import", "id": m, "language": "en", "items": [{"text": "one", "start": 0, "end": 1}, {"text": "two", "start": 0.5, "end": 2}]})),
        ("transcript", json!({"op": "set", "id": m, "words": [0, 0], "text": "first"})),
    ], out [
        (("transcript", json!({"op": "import", "id": m, "language": "en", "items": [{"text": "far", "start": 1e30, "end": 1e31}]})), ""),
        (("transcript", json!({"op": "import", "id": m, "language": too_long, "items": [{"text": "a", "start": 0, "end": 1}]})), ""),
    ]);
    never!("media.measured", "what is measured of a sound is measured by the program (`keyframe op=measure`)");
    never!("media.seen", "what is seen in pictures is found by the program (`media_analyze op=ocr`, `op=objects`)");
    never!("media.eye", "a pair whose right recording is removed is parted (`media_set op=remove`)");
    never!("project.scores", "a MIDI file is read into notes that can be (`score::Score::read`)");
    reach!("project.writing", in [
        ("title", json!({"op": "words", "words": ["Pouncey", "pouncey"]})),
        ("title", json!({"op": "words", "words": ["Pouncey"], "remove": true})),
    ], out [
        (("title", json!({"op": "words", "words": ["", "  "]})), ""),
    ]);
    reach!("media.marks", in [
        ("media_set", json!({"op": "mark", "ids": [m], "in": "0s", "out": "60s"})),
        ("media_set", json!({"op": "mark", "ids": [m], "in": "5s", "out": ""})),
    ], out [
        (("media_set", json!({"op": "mark", "ids": [m], "in": "9s", "out": "2s"})), ""),
        (("media_set", json!({"op": "mark", "ids": [m], "in": "-9s", "out": "2s"})), ""),
        (("media_set", json!({"op": "mark", "ids": [m], "out": "1e300s"})), ""),
    ]);
    never!("groups.count", "2,000 groups, see `the_gate_counts`");
    reach!("timeline.rate", in [("timeline", json!({"op": "create", "name": "r", "rate": "23.976"}))], out [
        (("timeline", json!({"op": "create", "name": "r", "rate": "29733/1000"})), "rate"),
    ]);
    reach!("timeline.rate.unknown", in [("timeline", json!({"op": "create", "name": "r", "rate": "120"}))], out [
        (("timeline", json!({"op": "create", "name": "r", "rate": "777"})), "rate"),
        (("project_settings", json!({"op": "set", "values": {"timeline_rate": "0.001"}})), "rate"),
    ]);
    reach!("timeline.size", in [
        ("timeline", json!({"op": "create", "name": "s", "size": [16, 16384]})),
        ("timeline", json!({"op": "create", "name": "s", "size": [1081, 1351]})),
        ("project_settings", json!({"op": "set", "values": {"timeline_size": [16384, 16]}})),
    ], out [
        (("param_set", json!({"target": format!("timeline:{}", i.seq), "values": {"size": [99999, 1]}})), "16"),
        (("timeline", json!({"op": "create", "name": "s", "size": [16386, 16]})), "16 to 16384"),
        (("project_settings", json!({"op": "set", "values": {"timeline_size": [1920000, 1080]}})), "16 to 16384"),
    ]);
    reach!("timeline.pixels", in [
        ("project_settings", json!({"op": "set", "values": {"timeline_pixel_aspect": "1:4", "timeline_size": [64, 16]}})),
        ("project_settings", json!({"op": "set", "values": {"timeline_pixel_aspect": 4, "timeline_size": [4096, 16]}})),
        ("project_settings", json!({"op": "set", "values": {"pixel_aspect": 0.25, "size": [16384, 16]}})),
        ("param_set", json!({"target": format!("timeline:{}", i.seq), "values": {"pixel_aspect": 1.85}})),
        ("timeline", json!({"op": "settings", "values": {"pixel_aspect": 0.75}})),
    ], out [
        (("project_settings", json!({"op": "set", "values": {"timeline_pixel_aspect": 4.01}})), "0.25 to 4"),
        (("project_settings", json!({"op": "set", "values": {"timeline_pixel_aspect": "1:5"}})), "0.25 to 4"),
        (("project_settings", json!({"op": "set", "values": {"timeline_pixel_aspect": 4, "timeline_size": [4098, 16]}})), "at most"),
        (("project_settings", json!({"op": "set", "values": {"pixel_aspect": 0.25, "size": [40, 16]}})), "at least"),
        (("param_set", json!({"target": format!("timeline:{}", i.seq), "values": {"pixel_aspect": 9}})), ""),
    ]);
    reach!("timeline.sample_rate", in [("project_settings", json!({"op": "set", "values": {"timeline_sample_rate": 96000}}))], out [
        (("project_settings", json!({"op": "set", "values": {"timeline_sample_rate": 4000000000u32}})), "one of"),
    ]);
    reach!("timeline.settings", in [
        ("timeline", json!({"op": "settings", "values": {"scaling": "none", "output": "pq", "peak_nits": 10000, "loudness_lufs": 0, "true_peak": 0}})),
        ("timeline", json!({"op": "settings", "values": {"scaling": "fit", "output": "rec709", "peak_nits": 48, "loudness_lufs": -60, "true_peak": -24}})),
    ], out [
        (("timeline", json!({"op": "settings", "values": {"scaling": 9}})), "scaling"),
        (("timeline", json!({"op": "settings", "values": {"scaling": "zoom"}})), "scaling"),
        (("timeline", json!({"op": "settings", "values": {"peak_nits": 10001}})), "peak_nits"),
        (("timeline", json!({"op": "settings", "values": {"loudness_lufs": -61}})), "loudness_lufs"),
        (("timeline", json!({"op": "settings", "values": {"true_peak": 0.5}})), "true_peak"),
    ]);
    reach!("timeline.start", in [
        ("project_settings", json!({"op": "set", "values": {"start_timecode": "23:59:59:24"}})),
        ("project_settings", json!({"op": "set", "values": {"start_timecode": "00:00:00:00"}})),
    ], out [(("project_settings", json!({"op": "set", "values": {"start_timecode": "99999999999999:00:00:00"}})), "")]);
    reach!("timeline.marks", in [("timeline", json!({"op": "set_range", "in": "1s", "out": "4s"}))], out [
        (("timeline", json!({"op": "set_range", "in": "4s", "out": "1s"})), ""),
    ]);
    reach!("timeline.markers", in [
        ("marker", json!({"op": "add", "at": "9s", "name": "late"})),
        ("marker", json!({"op": "add", "at": "0s", "name": "early", "dur": "3000s"})),
    ], out [
        (("marker", json!({"op": "add", "at": "1e300s"})), ""),
        (("marker", json!({"op": "add", "at": "0s", "dur": "9e17s"})), ""),
    ]);
    reach!("timeline.comments", in [
        ("review", json!({"op": "add", "at": "60s", "dur": "1s", "text": "late", "shapes": [{"kind": "rectangle", "points": [[0, 0], [1, 1]], "color": "#ff0000", "width": 3}]})),
    ], out [
        (("review", json!({"op": "add", "at": "1e300s", "text": "x"})), ""),
        (("review", json!({"op": "add", "at": "0s", "dur": "9e17s", "text": "x"})), ""),
        (("review", json!({"op": "add", "at": "0s", "text": "x", "shapes": [{"kind": "rectangle", "points": [[0, 0], [1e30, 1]]}]})), ""),
        (("review", json!({"op": "add", "at": "0s", "text": "x", "shapes": [{"kind": "rectangle", "points": []}]})), ""),
    ]);
    reach!("timeline.mixer", in [
        ("audio_bus", json!({"op": "add", "name": "voices", "sources": ["track:A1"]})),
        ("audio_bus", json!({"op": "add", "name": "all", "sources": ["bus:B1"]})),
        ("audio_bus", json!({"op": "send", "source": "track:A2", "to": "bus:B1", "level": -100, "pan": 100})),
        ("audio_bus", json!({"op": "group", "sources": ["track:A1", "track:A2"], "name": "faders"})),
    ], out [
        (("audio_bus", json!({"op": "route", "sources": ["track:A1"], "to": "bus:B9"})), ""),
        (("audio_bus", json!({"op": "add", "name": too_long})), "at most 4096"),
        (("batch", json!({"ops": [{"tool": "audio_bus", "args": {"op": "add", "name": "a"}}, {"tool": "audio_bus", "args": {"op": "add", "name": "b", "sources": ["bus:B1"]}}, {"tool": "audio_bus", "args": {"op": "route", "sources": ["bus:B2"], "to": "bus:B1"}}]})), "circle"),
    ]);
    never!("track.count", "1,000 tracks, see `the_gate_counts`");
    never!("track.kind", "tracks stay in the list they were made in");
    reach!("track.height", in [
        ("track", json!({"op": "set", "track": "V1", "values": {"height": 0}})),
        ("track", json!({"op": "set", "track": "V1", "values": {"height": 400}})),
    ], out [
        (("param_set", json!({"target": "track:V1", "values": {"height": 1e9}})), "0 and 400"),
        (("track", json!({"op": "set", "track": "V1", "values": {"height": -1}})), "0 to 400"),
        (("track", json!({"op": "set", "track": "V1", "values": {"height": 1e30}})), "0 to 400"),
    ]);
    reach!("clip.order", in [("edit", json!({"op": "swap", "clips": [v, w]}))], out []);
    reach!("clip.place", in [("edit", json!({"op": "move", "clips": [v], "to": "3599000s"}))], out [
        (("edit", json!({"op": "move", "clips": [v], "to": "3600001s"})), ""),
        (("title", json!({"op": "add", "text": "t", "at": "1e15s"})), ""),
    ]);
    reach!("clip.place.full", in [], out [(("edit", json!({"op": "insert_gap", "at": "0s", "dur": "3600000s"})), "")]);
    reach!("clip.length", in [("title", json!({"op": "add", "text": "t", "at": "900s", "dur": "1f"}))], out [
        (("title", json!({"op": "add", "text": "t", "at": "900s", "dur": "0f"})), ""),
        (("title", json!({"op": "add", "text": "t", "at": "900s", "dur": "9e15s"})), ""),
    ]);
    reach!("clip.grid", in [("edit", json!({"op": "move", "clips": [v], "dt": "0.0371s"}))], out []);
    reach!("clip.overlap", in [("edit", json!({"op": "move", "clips": [v], "dt": "2s"}))], out []);
    never!("clip.overlap.many", "clips of a track do not overlap");
    reach!("clip.speed", in [
        ("speed", json!({"op": "set", "clips": [v], "speed": 100})),
        ("speed", json!({"op": "set", "clips": [v], "speed": 0.01, "ripple": true})),
    ], out [
        (("speed", json!({"op": "set", "clips": [v], "speed": 101})), "100"),
        (("speed", json!({"op": "set", "clips": [v], "speed": 0})), ""),
    ]);
    reach!("clip.source", in [("trim", json!({"op": "slip", "clip": v, "delta": "-1s"}))], out [
        (("trim", json!({"op": "slip", "clip": v, "delta": "-1e300s"})), ""),
    ]);
    reach!("clip.ramp", in [("speed", json!({"op": "points", "clip": v, "points": [{"t": 0, "src": 0}, {"t": 2, "src": 3}]}))], out [
        (("speed", json!({"op": "points", "clip": v, "points": [{"t": 0, "src": 0}, {"t": 1e300, "src": 3}]})), ""),
    ]);
    reach!("clip.fades", in [("param_set", json!({"target": v, "values": {"fade_in": "3s", "fade_out": "1s"}})), ("param_set", json!({"target": v, "values": {"fade_in": "1s", "fade_out": "3s"}}))], out [
        (("param_set", json!({"target": v, "values": {"fade_in": "3s", "fade_out": "3s"}})), "fade_out can have 25 frames at most"),
    ]);
    reach!("clip.transition", in [
        ("transition", json!({"op": "set", "clips": [w], "edge": "head", "dur": "1s", "align": 1})),
        ("transition", json!({"op": "set", "clips": [w], "edge": "head", "dur": "1s", "align": 0})),
    ], out [
        (("transition", json!({"op": "set", "clips": [w], "edge": "head", "dur": "1s", "align": 1.5})), "0 to 1"),
        (("transition", json!({"op": "set", "clips": [w], "edge": "head", "dur": "1s", "align": -1e30})), "0 to 1"),
    ]);
    never!("clip.markers", "markers of clips come with clips; a command makes markers of timelines");
    never!("timeline.guides", "a guide far outside is refused by the edit, see b_edit.rs");
    never!("project.fields", "a field without a name is refused, one of a name that is there takes its place, see b_edit.rs");
    never!("marker.shapes", "a shape that cannot be drawn is refused by the edit, see b_edit.rs");
    never!("clip.chapters", "a chapter on a clip is refused by the edit, see chapters.rs");
    reach!("clip.cues", in [("marker", json!({"op": "add", "at": "1s", "dur": "1s", "role": "cue", "character": "ANNA"}))], out [
        (("marker", json!({"op": "add", "clip": v, "at": "1s", "role": "cue"})), "a cue is a marker of the timeline, not of a clip"),
    ]);
    never!("color.own", "what a project carries is what it names; no command writes that list");
    reach!("clip.media", in [("media_set", json!({"op": "remove", "ids": [m], "force": true}))], out []);
    reach!("clip.timeline", in [], out [(("timeline", json!({"op": "delete", "timeline": "cam"})), "nested")]);
    reach!("clip.loop", in [("compound", json!({"op": "create", "clips": [v, w], "name": "in"}))], out []);
    never!("clip.deep", "nine deep, which every edit that nests looks at (`check_nesting`)");
    reach!("clip.take", in [
        ("take", json!({"op": "add", "clip": v, "media": [m], "in": "20s", "out": "30s"})),
        ("take", json!({"op": "select", "clip": v, "take": 1})),
        ("take", json!({"op": "rate", "clip": v, "rating": 5, "note": "good"})),
    ], out [
        (("take", json!({"op": "select", "clip": v, "take": 99})), ""),
        (("take", json!({"op": "add", "clip": v, "media": [m], "in": "1e300s"})), ""),
    ]);
    reach!("clip.runs", in [
        ("title", json!({"op": "add", "text": "abcdef", "at": "20s", "runs": [{"from": 0, "to": 3, "size": 20, "weight": 900, "tracking": 5000, "baseline": -5}]})),
        ("title", json!({"op": "add", "text": "abcdef", "at": "30s", "runs": [{"from": 0, "to": 900, "size": 0.05, "weight": 100, "tracking": -500, "baseline": 5}]})),
    ], out [
        (("title", json!({"op": "add", "text": "abcdef", "at": "20s", "runs": [{"from": 0, "to": 3, "size": 900}]})), "0.05 to 20"),
        (("title", json!({"op": "add", "text": "abcdef", "at": "20s", "runs": [{"from": 3, "to": 3}]})), "later one"),
        (("title", json!({"op": "add", "text": "abcdef", "at": "20s", "runs": [{"from": 0, "to": 3, "weight": 1e30}]})), "100 to 900"),
    ]);
    reach!("clip.comp", in [
        ("comp", json!({"op": "effect", "clip": v, "name": "graph"})),
    ], out [
        (("comp", json!({"op": "effect", "clip": v, "comp": "comp:999999"})), ""),
        (("fx", json!({"op": "add", "clips": [v], "type": "comp"})), ""),
        (("place", json!({"source": {"kind": "comp", "comp": 999999}, "at": "0s"})), ""),
    ]);
    reach!("clip.angle", in [("compound", json!({"op": "switch", "clip": mc, "angle": 1, "at": "9s"}))], out [
        (("compound", json!({"op": "switch", "clip": mc, "angle": 99})), ""),
    ]);
    reach!("clip.group", in [
        ("grade_group", json!({"op": "add", "clips": [v], "name": "g"})),
        ("edit", json!({"op": "delete", "clips": [v]})),
    ], out [(("grade_group", json!({"op": "add", "clips": [v], "group": "group:999999"})), "")]);
    reach!("trims", in [
        ("color_manage", json!({"op": "trim", "target": "SDR", "values": {"output": "rec709", "peak_nits": 100}})),
        ("color_manage", json!({"op": "trim", "target": "SDR", "clips": [v], "values": {"exposure": 1e9, "zoom": -1e9}})),
        ("color_manage", json!({"op": "trim", "target": "SDR", "clips": [v], "values": {"exposure": 0.5}})),
        ("color_manage", json!({"op": "trim", "target": "SDR", "whole": true, "values": {"saturation": -100}})),
    ], out [
        (("color_manage", json!({"op": "trim", "target": "SDR", "clips": [v], "values": {"exposure": {"keys": [{"t": 0, "v": 0}, {"t": 1, "v": 1}]}}})), ""),
        (("color_manage", json!({"op": "trim", "target": "", "clips": [v], "values": {"exposure": 1}})), ""),
    ]);
    reach!("clip.link", in [
        ("track", json!({"op": "set", "track": "A1", "values": {"locked": true}})),
        ("edit", json!({"op": "unlink", "clips": [v]})),
        ("track", json!({"op": "set", "track": "A1", "values": {"locked": false}})),
        ("edit", json!({"op": "delete", "clips": [s], "linked": false})),
    ], out []);
    reach!("clip.stabilise", in [], out [(("param_set", json!({"target": v, "values": {"stab_smooth": 1e9, "stab_max_zoom": 1e9}})), "")]);
    reach!("grade.wires", in [("grade_node", json!({"op": "add", "clip": v, "kind": "corrector"}))], out [
        (("grade_node", json!({"op": "connect", "clip": v, "from": 999999, "to": i.node})), ""),
    ]);
    reach!("grade.circle", in [], out [(("grade_node", json!({"op": "connect", "clip": v, "from": i.node, "to": i.node})), "")]);
    reach!("grade.compound", in [
        ("grade_node", json!({"op": "compound", "clip": v, "nodes": [i.node], "label": "c"})),
        ("grade_node", json!({"op": "layer", "clip": v, "index": 2})),
    ], out [
        (("grade_node", json!({"op": "compound", "clip": v, "nodes": [i.node, 999999]})), ""),
        (("grade_node", json!({"op": "decompose", "clip": v, "node": i.node})), ""),
        (("grade_node", json!({"op": "layer", "clip": v, "index": 99})), ""),
        (("grade_node", json!({"op": "add", "clip": v, "graph": i.node, "kind": "corrector"})), "there is no compound node or layer"),
    ]);
    reach!("grade.values", in [
        ("grade", json!({"op": "set_curve", "clip": v, "curve": "y", "points": [[0, 0], [0.5, 0.6], [1, 1]]})),
        ("grade_node", json!({"op": "set", "clip": v, "node": i.node, "values": {"lut_mix": 1}})),
    ], out [
        (("grade_node", json!({"op": "set", "clip": v, "node": i.node, "pos": [1e30, 0]})), ""),
        (("grade_node", json!({"op": "set", "clip": v, "node": i.node, "values": {"lut_mix": 1.5}})), "0 to 1"),
        (("grade_node", json!({"op": "window_add", "clip": v, "node": i.node, "shape": "polygon", "points": [[0, 0], [1e30, 0], [1, 1]]})), ""),
        (("grade", json!({"op": "set_curve", "clip": v, "curve": "y", "points": [[0, 0], [0.5, 1e30], [1, 1]]})), ""),
    ]);
    reach!("comp", in [
        ("comp", json!({"op": "create", "name": "graph"})),
        ("comp", json!({"op": "add", "comp": "graph", "kind": "fx.gaussian_blur", "label": "soft"})),
    ], out [
        (("comp", json!({"op": "create", "name": too_long})), "at most 4096"),
        (("batch", json!({"ops": [{"tool": "comp", "args": {"op": "create", "name": "g"}}, {"tool": "comp", "args": {"op": "add", "comp": "g", "kind": "fx.gaussian_blur", "label": too_long}}]})), "at most 4096"),
        (("batch", json!({"ops": [{"tool": "comp", "args": {"op": "create", "name": "g"}}, {"tool": "comp", "args": {"op": "add", "comp": "g", "kind": "fx.gaussian_blur", "pos": [1e30, 0]}}]})), ""),
    ]);
    reach!("param.form", in [], out [(("param_set", json!({"target": v, "values": {"rotation": "left"}})), ""), (("param_set", json!({"target": v, "values": {"position": [1, 2, 3]}})), "")]);
    reach!("param.value", in [
        // says what it clamped
        ("param_set", json!({"target": v, "values": {"opacity": 1e9, "zoom": -1e9, "rotation": 1e30, "blend": "screen"}})),
        ("param_set", json!({"target": node, "values": {"gain": [1e30, -1e30, 0, 0], "exposure": 1e30}})),
        ("param_set", json!({"target": s, "values": {"volume": 1e9}})),
        ("param_set", json!({"target": "track:A1", "values": {"volume": -1e9, "pan": 1e9}})),
    ], out [(("param_set", json!({"target": v, "values": {"blend": "nothing"}})), "")]);
    reach!("param.keys", in [
        ("param_set", json!({"target": v, "values": {"opacity": {"keys": [{"t": 3, "v": 50}, {"t": 1, "v": 10}, {"t": 1, "v": 20}]}}})),
        ("keyframe", json!({"op": "add", "target": v, "param": "opacity", "at": "2s", "v": 30})),
    ], out [(("param_set", json!({"target": v, "values": {"opacity": {"keys": [{"t": 1e12, "v": 50}]}}})), "opacity: a key at 1000000000000 s is out of range: -3600000 to 3600000 s"),
        (("param_set", json!({"target": v, "values": {"opacity": 1e308}})), "values.opacity is 1e308, possible are 0 to 100 %"),
        (("param_set", json!({"target": v, "values": {"opacity": "abc"}})), "opacity: expected a number, not 'abc'"),
        (("marker", json!({"op": "add", "at": 99999999})), "a time of at most 1000:00:00.000"),
        (("title", json!({"op": "add", "text": "t", "at": "1s", "dur": 99999999})), "a duration of at most 1000:00:00.000"),
        (("project_settings", json!({"op": "set", "values": {"rate": "0"}})), "rate: '0' is not a frame rate: 1 to 1000"),
        (("project_settings", json!({"op": "set", "values": {"size": [-1, 5]}})), "each 16 to 16384, not [-1,5]"),
        (("track", json!({"op": "move", "track": "V1", "index": -5})), "index must be 0 to"),
        (("color_manage", json!({"op": "input", "ids": [m], "space": "nope"})), "Try: "),
        (("marker", json!({"op": "set", "id": 9999})), "no marker:9999")]);
    reach!("param.links", in [
        ("param_set", json!({"target": v, "values": {"opacity": {"link": "@clip.rotation + 1"}}})),
        ("link", json!({"op": "set", "target": format!("{w}.opacity"), "expression": format!("@clip:{}.opacity", i.v)})),
    ], out [
        (("param_set", json!({"target": v, "values": {"opacity": {"link": "@clip.opacity"}}})), "circle"),
        (("link", json!({"op": "set", "target": format!("{v}.opacity"), "expression": "@clip.opacity * 2"})), "circle"),
    ]);
    out
}
#[test]
fn every_rule_and_the_widest_values_of_the_commands() {
    let mut failed: Vec<String> = vec![];
    let all = reaches(kit().ids);
    for (rule, _, _) in RULES {
        if !all.iter().any(|r| r.rule == *rule) { failed.push(format!("{rule}: no commands named")) }
    }
    let (mut stored, mut refused) = (0, 0);
    for r in &all {
        assert!(RULES.iter().any(|x| x.0 == r.rule), "{}", r.rule);
        assert!(!r.why.is_empty() || !r.inside.is_empty() || !r.beyond.is_empty(), "{}", r.rule);
        // what a person would do, one after the other
        let k = kit();
        for (tool, a) in &r.inside {
            let short = a.to_string().chars().take(140).collect::<String>();
            match k.run(tool, a.clone()) {
                Err(e) => failed.push(format!("{}: {tool} {short}: refused: {}", r.rule, format!("{e:#}").chars().take(300).collect::<String>())),
                Ok(_) => stored += 1,
            }
            if let Err(e) = k.back() { failed.push(format!("{}: {tool} {short}: {e}", r.rule)) }
        }
        for ((tool, a), say) in &r.beyond {
            let k = kit();
            let short = a.to_string().chars().take(140).collect::<String>();
            let before = k.app.project();
            match k.run(tool, a.clone()) {
                // brought to what is possible, or nothing to do: it has to come back
                Ok(_) if say.is_empty() => {}
                Ok(o) => failed.push(format!("{}: {tool} {short}: accepted: {}", r.rule, o.to_string().chars().take(200).collect::<String>())),
                Err(e) => {
                    refused += 1;
                    let e = format!("{e:#}");
                    if !e.contains(say) { failed.push(format!("{}: {tool} {short}: the reason does not say '{say}': {}", r.rule, e.chars().take(300).collect::<String>())) }
                    if *k.app.project() != *before { failed.push(format!("{}: {tool} {short}: refused, but the project changed", r.rule)) }
                    if e.len() > 4000 { failed.push(format!("{}: {tool}: a reason of {} bytes", r.rule, e.len())) }
                }
            }
            if let Err(e) = k.back() { failed.push(format!("{}: {tool} {short}: {e}", r.rule)) }
        }
    }
    println!("{stored} calls at the limit stored, {refused} beyond it refused");
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
#[test]
fn the_gate_counts() {
    let k = kit();
    let s = k.app.project().active_sequence;
    let doc = &k.app.engine.doc;
    // up to the limit, at once
    doc.edit("tracks", "", |p| {
        while p.sequences[&s].video.len() < limits::TRACKS { edit::add_track(p, s, TrackKind::Video, None, "")?; }
        Ok(())
    }).unwrap();
    assert!(k.run("track", json!({"op": "add", "kind": "video"})).is_err());
    doc.edit("groups", "", |p| {
        while p.groups.len() < limits::GROUPS { let id = p.new_id(); p.groups.push(GradeGroup { id, name: format!("g{id}"), ..Default::default() }) }
        Ok(())
    }).unwrap();
    assert!(k.run("grade_group", json!({"op": "add", "clips": [format!("clip:{}", k.ids.v)], "name": "one more"})).is_err());
    k.back().unwrap();
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % n.max(1)
    }
    fn chance(&mut self, percent: usize) -> bool { self.below(100) < percent }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T { &v[self.below(v.len())] }
}
const NUMBERS: &[f64] = &[0.0, -0.0, 1.0, -1.0, 0.5, 2.25, -1.25, 1.5, 3.0, 7.0, 8.5, -9.0, 16.0, 48.0, 100.0, 101.0, 400.5, 1001.0, 4096.0, 16384.0, 16385.0, 1e5, 1e6, 1e9, -1e9, 4294967296.0, 9.3e18, 1e30, -1e30, 1e39, 1e300, 1e-9, 1e-300];
const TEXTS: &[&str] = &["", " ", "a", "name", "标题", "\u{0}", "line\nline", "../../x", "24", "29.97", "777/1", "0/0", "inf", "nan", "1e308s", "99999999999999999999f", "-3s", "2s", "50f", "00:00:03:00", "playhead", "start", "end", "video", "audio", "head", "tail", "managed", "rec709", "x:y"];
/// Tools that work on the project alone: no pictures, no files.
const TOOLS: &[&str] = &[
    "audio_automation", "audio_bus", "color_manage", "comp", "compound", "crop", "duration", "edit", "fade", "flag", "fx", "gap", "generator",
    "grade", "grade_group", "grade_node", "grade_version", "history", "immersive", "keyframe", "keywords", "link", "lut", "marker", "mask", "media_set",
    "media_subclip", "media_sync", "media_usage", "multicam", "nudge", "pan_zoom", "param_set", "place", "project_settings", "replace",
    "review", "select", "snapshot", "speed", "stabilize", "still", "subtitle", "take", "timeline", "timeline_build",
    "title", "track", "transcript", "transition", "trim", "variables", "variant",
];
/// With something for the commands of titles, sound, compositions, words, takes and comments; every other time only some of it.
fn full(n: usize) -> Kit {
    let k = kit();
    let (v, m) = (format!("clip:{}", k.ids.v), format!("media:{}", k.ids.media));
    let all: Vec<Call> = vec![
        ("comp", json!({"op": "effect", "clip": v, "name": "graph"})),
        ("comp", json!({"op": "add", "comp": "graph", "kind": "merge"})),
        ("comp", json!({"op": "add", "comp": "graph", "kind": "mask.path"})),
        ("audio_bus", json!({"op": "add", "name": "voices", "sources": ["track:A1"]})),
        ("audio_bus", json!({"op": "send", "source": "track:A2", "to": "bus:B1"})),
        ("audio_bus", json!({"op": "group", "sources": ["track:A1"], "name": "faders"})),
        ("take", json!({"op": "add", "clip": v, "media": [m], "in": "20s", "out": "30s"})),
        ("transcript", json!({"op": "import", "id": m, "language": "en", "items": [{"text": "one two three", "start": 1, "end": 3}, {"text": "four", "start": 4, "end": 5}]})),
        ("review", json!({"op": "add", "at": "2s", "text": "darker"})),
        ("title", json!({"op": "add", "text": "abcdef", "at": "20s", "runs": [{"from": 0, "to": 3, "size": 2}]})),
        ("param_set", json!({"target": v, "values": {"rotation": {"link": "@clip.opacity / 10"}}})),
        ("subtitle", json!({"op": "add", "text": "said", "at": "1s", "dur": "2s"})),
        ("mask", json!({"op": "add", "target": "fx:1", "shape": "ellipse"})),
        ("media_subclip", json!({"op": "create", "id": m, "in": "1s", "out": "9s"})),
    ];
    for (i, (tool, a)) in all.into_iter().enumerate() {
        if n % 2 == 0 || (n >> (i % 6)) & 1 == 0 { let _ = k.run(tool, a); }
    }
    k
}
fn value(r: &mut Rng, p: &Project, key: &str, schema: &Value, depth: usize) -> Value {
    let s = p.active();
    let clips: Vec<String> = s.iter().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).map(|c| format!("clip:{}", c.id)).collect();
    let nodes: Vec<(Id, Id)> = s.iter().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).flat_map(|c| c.grade.iter().flat_map(move |g| g.nodes.iter().map(move |n| (c.id, n.id)))).collect();
    let clip = |r: &mut Rng| if clips.is_empty() { json!("all") } else { json!(r.pick(&clips)) };
    let node = |r: &mut Rng| if nodes.is_empty() { json!(1) } else { let n = *r.pick(&nodes); if r.chance(50) { json!(n.1) } else { json!(format!("node:{}/{}", n.0, n.1)) } };
    let media = |r: &mut Rng| { let m: Vec<Id> = p.media.keys().copied().collect(); if m.is_empty() { json!("media:1") } else { json!(format!("media:{}", r.pick(&m))) } };
    let time = |r: &mut Rng| match r.below(6) { 0 => json!(*r.pick(NUMBERS)), 1 => json!(*r.pick(TEXTS)), 2 => json!(format!("{}f", r.below(400))), _ => json!(format!("{}s", r.below(30))) };
    if r.chance(8) { return json!(*r.pick(NUMBERS)) }
    if r.chance(6) { return json!(*r.pick(TEXTS)) }
    if let Some(e) = schema["enum"].as_array().filter(|e| !e.is_empty()) { return r.pick(e).clone() }
    let comp = |r: &mut Rng| { let c: Vec<Id> = p.comps.keys().copied().collect(); if c.is_empty() || r.chance(20) { json!("graph") } else { json!(format!("comp:{}", r.pick(&c))) } };
    let inner = |r: &mut Rng| { let n: Vec<Id> = p.comps.values().flat_map(|c| c.nodes.iter().map(|n| n.id)).collect(); if n.is_empty() { json!(1) } else { json!(*r.pick(&n)) } };
    let strip = |r: &mut Rng| json!(*r.pick(&["track:A1", "track:A2", "bus:B1", "bus:B2", "main", "none", "track:V1"]));
    match key {
        "comp" => comp(r),
        "bus" => json!(*r.pick(&["B1", "B2", "voices", "bus:999"])),
        "sources" => json!((0..1 + r.below(2)).map(|_| strip(r)).collect::<Vec<_>>()),
        "to" | "source" if s.is_some_and(|s| !s.buses.is_empty()) && r.chance(40) => strip(r),
        "node" | "nodes" | "from" | "to" if !p.comps.is_empty() && r.chance(40) => if key == "nodes" { json!([inner(r)]) } else { inner(r) },
        "kind" => json!(*r.pick(&["merge", "fx.gaussian_blur", "mask.path", "shape", "text", "media", "timeline", "group", "pinyin", "nope"])),
        "runs" => json!([{"from": *r.pick(NUMBERS), "to": *r.pick(NUMBERS), "size": *r.pick(NUMBERS)}, {"from": 0, "to": 1 + r.below(9), "weight": *r.pick(NUMBERS), "tracking": *r.pick(NUMBERS), "baseline": *r.pick(NUMBERS), "color": [*r.pick(NUMBERS), 0, 0, 1]}]),
        "shapes" => json!([{"kind": *r.pick(&["stroke", "line", "arrow", "rectangle", "ellipse", "x"]), "points": [[*r.pick(NUMBERS), 0.5], [1, *r.pick(NUMBERS)]], "width": *r.pick(NUMBERS)}]),
        "shape" => json!(*r.pick(&["ellipse", "rectangle", "path", "polygon", "circle", "1"])),
        "words" | "chars" => json!([*r.pick(NUMBERS), r.below(5)]),
        "items" => json!([{"text": *r.pick(TEXTS), "start": *r.pick(NUMBERS), "end": *r.pick(NUMBERS)}, {"text": "a b", "start": r.below(9), "end": r.below(19)}]),
        "gaps" => json!([format!("V1@{}f", r.below(400)), format!("A1@{}s", r.below(30))]),
        "expression" => json!(*r.pick(&["@clip.rotation", "@clip.opacity * 2", "1 / 0", "time", "@clip.position.x", "((", ""])),
        "id" | "ids" if s.is_some_and(|s| !s.comments.is_empty()) && r.chance(50) => { let c = s.map(|s| s.comments[0].uid.clone()).unwrap_or_default(); if key == "id" { json!(c) } else { json!([c]) } }
        "id" => media(r),
        "left" | "right" | "top" | "bottom" => json!(*r.pick(&["10%", "120px", "-5%", "1e30px", "99%", "x"])),
        "length" | "by" | "step" | "pre" | "post" | "gap" | "keep_time" | "curve_in" => time(r),
        "clips" => if r.chance(30) { json!(*r.pick(&["all", "video", "audio", "track:V1"])) } else { json!((0..1 + r.below(3)).map(|_| clip(r)).collect::<Vec<_>>()) },
        "clip" | "reference" => clip(r),
        "from" | "to" if r.chance(50) => if r.chance(50) { clip(r) } else { node(r) },
        "node" | "after" | "before" => node(r),
        "nodes" | "targets" => json!((0..1 + r.below(2)).map(|_| node(r)).collect::<Vec<_>>()),
        "target" => match r.below(9) { 0 => media(r), 1 => json!("project"), 2 => json!("master"), 3 => json!("track:V1"), 4 => json!("track:A1"), 5 => node(r), 6 => json!(format!("timeline:{}", p.active_sequence)), _ => clip(r) },
        "ids" | "media" => json!([media(r)]),
        "track" => json!(*r.pick(&["V1", "V2", "A1", "A2", "S1", "master", "V9"])),
        "tracks" => json!(["V1"]),
        "timeline" => return if r.chance(80) { Value::Null } else { json!(*r.pick(&["one", "two", "cam", "nope"])) },
        "at" | "dt" | "dur" | "duration" | "delta" | "in" | "out" | "offset" => time(r),
        "source" => match r.below(3) { 0 => media(r), 1 => json!({"kind": "title", "text": *r.pick(TEXTS)}), _ => json!({"media": media(r), "in": time(r), "out": time(r), "speed": *r.pick(NUMBERS)}) },
        "param" => json!(*r.pick(&["opacity", "position", "volume", "exposure", "gain", "zoom", "rotation"])),
        "curve" => json!(*r.pick(&["y", "r", "g", "b", "hue_hue", "lum_sat"])),
        "points" => json!((0..r.below(5)).map(|_| if r.chance(50) { json!([*r.pick(NUMBERS), *r.pick(NUMBERS)]) } else { json!({"t": *r.pick(NUMBERS), "src": *r.pick(NUMBERS)}) }).collect::<Vec<_>>()),
        "name" | "text" | "note" | "label" => match r.below(5) { 0 => json!(long(limits::NAME + r.below(2))), 1 => json!(long(1 + r.below(9000))), _ => json!(*r.pick(TEXTS)) },
        "values" => {
            const KEYS: &[&str] = &["name", "notes", "note", "rating", "exposure", "keywords", "size", "rate", "pixel_aspect", "timeline_pixel_aspect", "sample_rate", "start_timecode", "timeline_rate", "timeline_size", "timeline_sample_rate", "peak_nits", "paper_white", "opacity", "position", "zoom", "rotation", "crop", "volume", "pan", "gain", "lift", "gamma", "saturation", "blend", "fade_in", "fade_out", "speed", "height", "locked", "sync_lock", "lut_mix", "look_mix", "label", "enabled", "color", "text", "font_size", "align", "duration", "time", "angle", "drop_frame", "color_space", "weight", "size", "tracking", "stroke_width", "shadow_blur", "runs", "link", "crop_stays", "muted", "solo", "format", "output", "automation", "scaling", "loudness_lufs", "true_peak", "lut_mix", "stream", "pos", "track_pos", "track_scale", "radius", "amount", "media", "stab_smooth", "ease", "missing"];
            let mut o = serde_json::Map::new();
            for _ in 0..1 + r.below(3) {
                let v = match r.below(9) {
                    0 => json!(*r.pick(TEXTS)),
                    1 => json!([*r.pick(NUMBERS), *r.pick(NUMBERS)]),
                    2 => json!([*r.pick(NUMBERS), *r.pick(NUMBERS), *r.pick(NUMBERS), *r.pick(NUMBERS)]),
                    3 => json!({"keys": [{"t": *r.pick(NUMBERS), "v": *r.pick(NUMBERS)}, {"t": 1, "v": *r.pick(NUMBERS)}]}),
                    4 => json!({"add": *r.pick(NUMBERS)}),
                    5 => json!({"mul": *r.pick(NUMBERS)}),
                    6 => json!(r.chance(50)),
                    _ => json!(*r.pick(NUMBERS)),
                };
                o.insert(r.pick(KEYS).to_string(), v);
            }
            Value::Object(o)
        }
        _ => match schema["type"].as_str() {
            Some("number" | "integer") => if r.chance(50) { json!(r.below(8)) } else { json!(*r.pick(NUMBERS)) },
            Some("boolean") => json!(r.chance(50)),
            Some("array") if depth < 2 => json!((0..r.below(4)).map(|_| value(r, p, "", &schema["items"], depth + 1)).collect::<Vec<_>>()),
            Some("object") => json!({}),
            _ => json!(*r.pick(TEXTS)),
        },
    }
}
/// POUNCE_RANGE = random calls (default 3 000, 100 000 in release); POUNCE_RANGE_SEED = other ones.
#[test]
fn whatever_is_accepted_comes_back_as_it_is() {
    let get = |k: &str| std::env::var(k).ok().and_then(|x| x.parse::<usize>().ok());
    let n = get("POUNCE_RANGE").unwrap_or(if cfg!(debug_assertions) { 3_000 } else { 100_000 });
    let mut r = Rng((get("POUNCE_RANGE_SEED").unwrap_or(1) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let (mut stored, mut refused, mut range) = (0, 0, 0);
    let mut failed: std::collections::BTreeMap<String, (usize, String)> = Default::default();
    let mut gate: std::collections::BTreeMap<String, usize> = Default::default();
    let mut k = kit();
    let defs: Vec<_> = TOOLS.iter().map(|t| pn_commands::find(t).unwrap_or_else(|| panic!("{t}"))).collect();
    for i in 0..n {
        if i % 120 == 0 { k = full(i / 120) }
        let def = *r.pick(&defs);
        let p = k.app.project();
        let schema = def.input_schema();
        let mut a = serde_json::Map::new();
        if !def.ops.is_empty() {
            let op = *r.pick(def.ops);
            if ["export", "import", "save", "load", "restore", "undo", "redo", "auto", "match"].iter().any(|w| op.contains(w)) { continue }
            // pictures, sound, files, what this Mac is asked for
            if ["languages", "allow", "render", "analyze", "analyse", "find", "publish", "collect", "object", "make", "reframe", "resync", "ruby", "fonts"].contains(&op) { continue }
            a.insert("op".into(), json!(op));
        }
        for (key, s) in schema["properties"].as_object().into_iter().flatten() {
            if matches!(key.as_str(), "op" | "dry_run" | "expect_rev" | "path" | "paths" | "files") || !r.chance(38) { continue }
            let v = value(&mut r, &p, key, s, 0);
            if !v.is_null() { a.insert(key.clone(), v); }
        }
        let a = Value::Object(a);
        let before = k.app.project();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| k.run(def.name, a.clone())));
        let what = match res {
            Err(_) => Some("a panic".to_string()),
            Ok(Err(e)) => {
                refused += 1;
                if let Some((_, why)) = format!("{e:#}").split_once("out of range: ") {
                    range += 1;
                    let class: String = why.chars().filter(|c| !c.is_ascii_digit()).take(70).collect();
                    *gate.entry(format!("{} {}: {class}", def.name, a["op"].as_str().unwrap_or(""))).or_insert(0usize) += 1;
                }
                (*k.app.project() != *before).then(|| "refused, but the project changed".to_string())
            }
            Ok(Ok(_)) => {
                stored += 1;
                k.back().err()
            }
        };
        if let Some(w) = what {
            let class: String = format!("{} {}", def.name, w).chars().filter(|c| !c.is_ascii_digit()).take(90).collect();
            let e = failed.entry(class).or_insert((0, format!("call {i}: {} {}: {w}", def.name, a.to_string().chars().take(500).collect::<String>())));
            e.0 += 1;
            k = full(i);
        }
    }
    println!("{n} calls: {stored} accepted, {refused} refused ({range} by the gate)");
    gate.iter().for_each(|(what, n)| println!("  {n} x {what}"));
    assert!(failed.is_empty(), "{}", failed.values().map(|(n, x)| format!("{n} x {x}")).collect::<Vec<_>>().join("\n"));
}
/// A project that no file can hold is not written: the one on disk stays.
#[test]
fn a_project_too_large_for_a_file_is_not_written() {
    let k = kit();
    let dir = std::env::temp_dir().join(format!("pounce-range-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("p.pounce");
    k.run("project", json!({"op": "save_as", "path": path})).unwrap();
    let old = std::fs::read(&path).unwrap();
    // five hundred megabytes of notes, each of a size that a note may have
    let note = long(limits::TEXT);
    k.app.engine.doc.edit("notes", "", |p| {
        for i in 0..520 { let id = p.new_id(); p.bins.push(Bin { id, name: format!("b{i}"), query: note.clone(), ..Default::default() }) }
        Ok(())
    }).unwrap();
    let e = format!("{:#}", k.run("project", json!({"op": "save"})).unwrap_err());
    assert!(e.contains("at most 512"), "{e}");
    assert!(std::fs::read(&path).unwrap() == old);
    k.app.engine.doc.undo();
    k.run("project", json!({"op": "save"})).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
