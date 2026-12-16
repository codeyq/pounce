//! What opening a damaged file does (docs/PROJECT_FORMAT.md, "Damage"): one case for every rule, and the same case without the rule.
mod common;
#[path = "common/sound.rs"]
mod sound;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::load::{Outcome, RULES, settle, without};
use pn_model::serialize::*;
use pn_model::*;
use serde_json::{Value, json};
use sound::sound;
use std::sync::Arc;
use std::time::Instant;

fn f(n: i64) -> Time { R24.from_frame(n) }
/// A project with something for every rule, as a file, and where things are in it.
struct Full { v: Value, p: Project, s: Id, inner: Id, cams: Id, m: Id, a: Id, sound: Id, comp: Id, mc: Id, node: Id, graph: Id }
impl Full {
    fn new() -> Full {
        let mut g = Rig::new(R24);
        let s = g.s;
        g.p.uuid = "0123456789abcdef".into();
        let (a, b, c) = (g.put(0, 0, 100), g.put(100, 300, 400), g.put(200, 500, 600));
        g.put_v(40, 500, 600, "V2");
        set_transition(&mut g.p, s, b.0, true, Some(Transition { dur: f(12), ..Default::default() })).unwrap();
        let (inner, comp) = make_compound(&mut g.p, s, &[c.0, c.1], "nested").unwrap();
        let cams = make_multicam(&mut g.p, &[g.m, g.m], &[Time::ZERO, Time(7)], "cam", R24).unwrap();
        let mc = place(&mut g.p, s, &SourceSpec { kind: ClipKind::Multicam, sequence: cams, ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0];
        add_subtitle(&mut g.p, s, None, f(10), f(50), "字幕").unwrap();
        add_marker(&mut g.p, s, Marker { t: f(10), dur: f(5), name: "one".into(), ..Default::default() }).unwrap();
        add_marker(&mut g.p, s, Marker { t: f(90), name: "two".into(), ..Default::default() }).unwrap();
        let second = add_node(&mut g.p, s, a.0, NodeType::Corrector, 0, false, false).unwrap();
        let p = &mut g.p;
        let w = p.new_id();
        let node = mutate_grade(p, s, a.0, |x| {
            x.nodes[0].params.set(schemas::node(), "exposure", [0.5, 0.0, 0.0, 0.0], None)?;
            x.nodes[0].curves.y = vec![[0.0, 0.1], [0.3, 0.35], [1.0, 1.0]];
            x.nodes[0].windows.push(Window { id: w, kind: WindowType::Polygon, points: vec![[0.1, 0.1], [0.9, 0.1], [0.5, 0.9]], outline: Some(Outline { last: 10, size: 512, ..Default::default() }), ..Default::default() });
            Ok(x.nodes[0].id)
        })
        .unwrap();
        assert_ne!(node, second);
        let (bin, inside, group, still, job, fx, afx, mark, master) = (p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id());
        p.bins.push(Bin { id: bin, name: "bin".into(), ..Default::default() });
        p.bins.push(Bin { id: inside, parent: bin, name: "inside".into(), ..Default::default() });
        let m = p.media_mut(g.m).unwrap();
        (m.bin, m.mark_in, m.mark_out) = (bin, Some(f(3)), Some(f(30)));
        // the window of a group follows every clip: its outline has no last frame
        let open = Window { id: p.new_id(), kind: WindowType::Matte, outline: Some(Outline { first: 0, last: -1, size: 320, ..Default::default() }), ..Default::default() };
        let mut pre = default_grade(p);
        pre.nodes[0].windows.push(open);
        p.groups.push(GradeGroup { id: group, name: "g".into(), pre: Some(Arc::new(pre)), ..Default::default() });
        let x = p.clip_mut(s, a.0).unwrap();
        x.group = group;
        x.fx.push(Effect::new(fx, "glow"));
        x.markers.push(Marker { id: mark, t: f(2), ..Default::default() });
        x.stabilization = Some(Box::new(Stabilize::default()));
        (x.fade_in, x.fade_out) = (f(5), f(6));
        x.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(f(1), 10.0)).unwrap();
        x.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(f(9), 90.0)).unwrap();
        x.video.set(schemas::clip_video(), "position", [4.0, 5.0, 0.0, 0.0], None).unwrap();
        p.clip_mut(s, b.0).unwrap().remap = vec![RemapPoint { t: f(0), src: f(0), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: f(200), src: f(100), interp: Interp::Linear, ..Default::default() }];
        Arc::make_mut(&mut p.seq_mut(s).unwrap().audio[0]).afx.push(Effect::new(afx, "reverb"));
        // nobody chose its rate: kept, whatever is in it
        p.seq_mut(inner).unwrap().auto = true;
        let q = p.seq_mut(s).unwrap();
        q.master_fx.push(Effect::new(master, "limiter"));
        (q.mark_in, q.mark_out) = (Some(f(10)), Some(f(60)));
        let grade = default_grade(p);
        p.stills.push(Still { id: still, name: "still".into(), grade: Arc::new(grade), ..Default::default() });
        p.queue.push(RenderJob { id: job, name: "job".into(), mark_in: Some(f(3)), ..Default::default() });
        p.camera_rules.push(CameraRule { matches: "nlog".into(), ..Default::default() });
        // words, takes, comments, a mixer, a composition and a link
        let word = |a: i64, t: &str| Word { start: f(a), end: f(a + 5), text: t.into(), ..Default::default() };
        let m = p.media_mut(g.m).unwrap();
        m.transcripts = vec![Arc::new(Transcript { language: "en".into(), words: vec![word(0, "one"), word(6, "two")], ..Default::default() })];
        let sign = seen::Sight { from: f(0), to: f(9), text: "EXIT".into(), sure: 0.5, places: vec![seen::Place { t: f(0), at: [0.1, 0.2, 0.3, 0.4] }] };
        m.seen = vec![Arc::new(seen::Seen { sights: vec![sign], ..Default::default() })];
        let x = p.clip_mut(s, b.0).unwrap();
        x.takes = vec![Take { media: g.m, dur: x.dur, src_in: x.src_in, name: "a".into(), ..Default::default() }; 2];
        x.video.set_link(schemas::clip_video(), "opacity", "@clip.rotation").unwrap();
        let (bus, send, vca, graph, load, dim, e) = (p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id());
        let q = p.seq_mut(s).unwrap();
        q.comments.push(Comment { uid: "c1".into(), t: f(10), dur: f(2), text: "darker".into(), ..Default::default() });
        q.buses = vec![Arc::new(Bus { id: bus, name: "voices".into(), ..Default::default() })];
        q.vcas = vec![Vca { id: vca, name: "all".into(), ..Default::default() }];
        Arc::make_mut(&mut q.audio[0]).feed = Feed { out: bus, sends: vec![SendTo { id: send, bus, ..Default::default() }], vca, ..Default::default() };
        let nodes = vec![
            CompNode { id: load, kind: "timeline".into(), sequence: inner, ..CompNode::new(load, "timeline") },
            CompNode { inputs: vec![load], ..CompNode::new(dim, "fx.gaussian_blur") },
        ];
        let published = vec![Published { id: "soft".into(), name: "Soft".into(), node: dim, param: "radius".into(), ..Default::default() }];
        p.add_comp(Comp { id: graph, name: "graph".into(), nodes, output: dim, published, ..Default::default() });
        p.clip_mut(s, b.0).unwrap().fx.push(Effect { comp: graph, ..Effect::new(e, "comp") });
        g.ok();
        let v = serde_json::from_str(&project_bytes(&g.p, None).unwrap()).unwrap();
        Full { v, s, inner, cams, m: g.m, a: a.0, sound: a.1, comp, mc, node, graph, p: g.p }
    }
    /// The object with this id.
    fn at<'v>(&self, v: &'v mut Value, id: Id) -> &'v mut Value {
        fn find(v: &Value, id: Id, path: String) -> Option<String> {
            match v {
                Value::Object(o) if o.get("id").and_then(Value::as_u64) == Some(id) => Some(path),
                Value::Object(o) => o.iter().find_map(|(k, x)| find(x, id, format!("{path}/{k}"))),
                Value::Array(a) => a.iter().enumerate().find_map(|(i, x)| find(x, id, format!("{path}/{i}"))),
                _ => None,
            }
        }
        let p = find(v, id, String::new()).unwrap();
        v.pointer_mut(&p).unwrap()
    }
    fn tl<'v>(&self, v: &'v mut Value) -> &'v mut Value { v["sequences"].get_mut(self.s.to_string()).unwrap() }
    fn track<'v>(&self, v: &'v mut Value, kind: &str) -> &'v mut Value { &mut self.tl(v)[kind][0] }
    fn in_graph<'v>(&self, v: &'v mut Value) -> &'v mut Value { v["comps"].get_mut(self.graph.to_string()).unwrap() }
    fn clip<'v>(&self, v: &'v mut Value, i: usize) -> &'v mut Value { &mut self.track(v, "video")["clips"][i] }
}
fn open(v: &Value) -> Result<Project> { project_from_str(&v.to_string(), None) }
fn clip(p: &Project, id: Id) -> Option<ClipRef> { p.sequences.values().find_map(|s| s.clip(id).cloned()) }
fn on_track(p: &Project, s: Id, id: Id) -> Option<String> { p.sequences[&s].find(id).map(|x| x.0.name.clone()) }

type Change = Box<dyn Fn(&mut Value, &Full)>;
type Holds = Box<dyn Fn(&Project, &Full) -> bool>;
/// (rule, what is said, the damage, what it is afterwards). Refusals: the third is what the reason says, nothing holds afterwards.
fn cases() -> Vec<(&'static str, &'static str, Change, Holds)> {
    let mut c: Vec<(&'static str, &'static str, Change, Holds)> = vec![];
    macro_rules! case { ($rule:literal, $say:literal, |$v:ident, $x:ident| $do:expr, |$p:ident, $y:ident| $holds:expr) => { c.push(($rule, $say, Box::new(|$v, $x| { let _ = $x; $do; }), Box::new(|$p, $y| { let _ = $y; $holds }))); } }
    // the file
    case!("file.field", "object 8 'clip1.mov': speed", |v, x| x.clip(v, 0)["speed"] = json!("fast"), |_p, _x| true);
    case!("file.field", "object 1 'clip1.mov': info", |v, x| v["media"]["1"]["info"] = json!([]), |_p, _x| true);
    case!("file.field", "auto", |v, x| v["sequences"][x.inner.to_string()]["auto"] = json!("yes"), |_p, _x| true);
    case!("file.field", "the project: bins", |v, x| v["bins"] = json!(7), |_p, _x| true);
    case!("file.missing", "timeline 6 'T': its picture tracks are not in the file", |v, x| x.tl(v).as_object_mut().unwrap().remove("video"), |p, x| p.sequences[&x.s].video.is_empty() && notes(p).contains("timeline 6 'T': 4 picture clip(s) that sound is linked to are not in the file, of 'clip1.mov', 'nested', 'cam'"));
    case!("file.missing", "timeline 6 'T': its sound tracks are not in the file", |v, x| x.tl(v).as_object_mut().unwrap().remove("audio"), |p, _x| notes(p).contains("4 sound clip(s) that pictures are linked to are not in the file"));
    case!("file.missing", "track V1 of 'T': its clips are not in the file", |v, x| x.track(v, "video").as_object_mut().unwrap().remove("clips"), |p, x| p.sequences[&x.s].video[0].clips.is_empty());
    case!("file.missing", "media 1 'clip1.mov': its path is not in the file", |v, _x| v["media"]["1"].as_object_mut().unwrap().remove("path"), |p, x| p.media[&x.m].path.is_empty());
    case!("file.missing", "clip 8 'clip1.mov' on track V1 of 'T': its inputs is not in the file", |v, x| x.at(v, x.node).as_object_mut().unwrap().remove("inputs"), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().node(x.node).unwrap().inputs == [0]);
    case!("file.missing", "the project: its media are not in the file", |v, _x| v.as_object_mut().unwrap().remove("media"), |p, x| p.media.values().all(|m| m.offline) && clip(p, x.a).is_some());
    case!("file.missing", "the project: its color is not in the file", |v, _x| v.as_object_mut().unwrap().remove("color"), |p, _x| p.color == Project::default().color);
    case!("file.lost", "its timelines are not in the file", |v, _x| v.as_object_mut().unwrap().remove("sequences"), |_p, _x| true);
    case!("file.lost", "timeline 6 'T': its frame rate is not in the file", |v, x| x.tl(v).as_object_mut().unwrap().remove("rate"), |_p, _x| true);
    case!("timeline.lost", "timeline 6 'T': 4 picture clip(s) that sound is linked to are not in the file, of 'clip1.mov', 'nested', 'cam'", |v, x| x.track(v, "video")["clips"] = json!([]), |p, x| p.sequences[&x.s].video[0].clips.is_empty());
    case!("clip.place", "its start is not in the file; it is behind everything", |v, x| x.clip(v, 1).as_object_mut().unwrap().remove("start"), |p, x| p.sequences[&x.s].video.last().unwrap().name == "Recovered");
    case!("file.number", "object 1 'clip1.mov': exposure is empty, it has its default", |v, x| v["media"]["1"]["exposure"] = Value::Null, |p, x| p.media[&x.m].exposure == 0.0);
    case!("file.number", "auto is empty, it has its default", |v, x| v["sequences"][x.inner.to_string()]["auto"] = Value::Null, |p, x| !p.seq(x.inner).unwrap().auto);
    case!("file.number", "speed is no number, it has its default", |v, x| x.clip(v, 0)["speed"] = json!(1e300), |p, x| clip(p, x.a).unwrap().speed == 1.0);
    // ids
    case!("id.room", "leaves no room", |v, x| x.clip(v, 0)["id"] = json!((1u64 << 53) - 5), |_p, _x| true);
    case!("id", "had the id 0", |v, x| x.clip(v, 0)["id"] = json!(0), |p, x| clip(p, x.a).is_none());
    case!("id", "which another object has", |v, x| { let id = x.clip(v, 0)["id"].clone(); x.clip(v, 1)["id"] = id }, |p, x| clip(p, x.a).is_some());
    case!("id", "which another object has", |v, x| { let n = x.at(v, x.node).clone(); x.clip(v, 1)["grade"] = json!({"nodes": [n], "output": x.node}) }, |p, x| {
        let g = p.sequences[&x.s].video[0].clips[1].grade.clone().unwrap();
        g.nodes[0].id != x.node && g.output == g.nodes[0].id
    });
    case!("id", "effect 'glow' of clip", |v, x| { let id = x.clip(v, 0)["id"].clone(); x.clip(v, 0)["fx"][0]["id"] = id }, |_p, _x| true);
    case!("id", "composition 6 'graph': had the id 6", |v, x| {
        let o = v["comps"].as_object_mut().unwrap().remove(&x.graph.to_string()).unwrap();
        v["comps"]["6"] = o;
        v["comps"]["6"]["id"] = json!(6);
        x.clip(v, 1)["fx"][0]["comp"] = json!(6);
    }, |p, x| { let c = &p.sequences[&x.s].video[0].clips[1]; c.fx[0].comp != 6 && p.comps[&c.fx[0].comp].name == "graph" });
    case!("id", "a bus, group or send", |v, x| { let id = x.clip(v, 0)["id"].clone(); x.tl(v)["buses"][0]["id"] = id.clone(); let t = x.track(v, "audio"); t["feed"]["out"] = id.clone(); t["feed"]["sends"][0]["bus"] = id }, |p, x| {
        let s = &p.sequences[&x.s];
        s.buses[0].id != x.a && s.audio[0].feed.out == s.buses[0].id && s.audio[0].feed.sends[0].bus == s.buses[0].id
    });
    case!("id.next", "the counter of ids was 3", |v, x| v["next_id"] = json!(3), |p, x| p.next_id >= x.p.next_id);
    case!("id.next", "the counter of ids was", |v, x| v["next_id"] = json!(u64::MAX), |p, x| p.next_id < 1 << 40);
    // text
    case!("text", "its name had 5000 bytes", |v, x| x.clip(v, 0)["name"] = json!("é".repeat(2500)), |p, x| clip(p, x.a).unwrap().name.len() == 4096);
    case!("text", "its path had", |v, x| v["media"]["1"]["path"] = json!("/".repeat(9000)), |p, x| p.media[&x.m].path.len() == 4096);
    case!("text", "note had", |v, x| x.clip(v, 0)["note"] = json!("x".repeat(3 << 20)), |p, x| clip(p, x.a).unwrap().note.len() == 1 << 20);
    case!("text", "text was longer", |v, x| x.clip(v, 0)["gen_params"] = json!({"text": "x".repeat(3 << 20)}), |p, x| clip(p, x.a).unwrap().gen_params.text("text").len() == 1 << 20);
    // project
    case!("project.uuid", "identity", |v, x| v["uuid"] = json!("../../x"), |p, _x| p.uuid.len() == 32);
    case!("project.defaults", "size of new timelines was 0x7", |v, x| { v["default_w"] = json!(0); v["default_h"] = json!(7) }, |p, _x| (p.default_w, p.default_h) == (3840, 2160));
    case!("project.defaults", "frame rate of new timelines", |v, x| v["default_rate"] = json!("29733/1000"), |p, _x| p.default_rate == FrameRate::new(30000, 1001));
    case!("project.defaults", "new timelines: scaling was 9", |v, _x| v["default_scaling"] = json!(9), |p, _x| p.default_scaling == 3);
    case!("project.defaults", "sample rate of new timelines", |v, x| v["default_sample_rate"] = json!(1), |p, _x| p.default_sample_rate == 48000);
    case!("project.color", "reference white was 0, it is 203", |v, _x| v["color"]["paper_white"] = json!(0), |p, _x| p.color.paper_white == 203.0);
    case!("project.color", "display peak was -3", |v, x| v["color"]["peak_nits"] = json!(-3.0), |p, _x| p.color.peak_nits == 100.0);
    // (the LUT of a recording may be done further than all of it, up to twice: limits::LOOKS)
    case!("project.color", "mix of its LUT was 7", |v, x| v["camera_rules"][0]["pipeline"]["lut_mix"] = json!(7.0), |p, _x| p.camera_rules[0].pipeline.lut_mix == 2.0);
    case!("color.id", "the project: its output colour space 'foo' is unknown, Rec.709 Gamma 2.4 stands in for it", |v, _x| v["color"]["output"] = json!("foo"), |p, _x| p.color.output == "foo" && p.foreign.repaired() == 0);
    case!("color.id", "the project: its working colour space 'bar' is unknown, DaVinci Intermediate stands in for it", |v, _x| v["color"]["working"] = json!("bar"), |p, _x| p.color.working == "bar");
    case!("color.id", "the project: its display transform 'ACES 9' is unknown, Pounce stands in for it", |v, _x| v["color"]["drt"] = json!("ACES 9"), |p, _x| p.color.drt == "ACES 9");
    case!("color.id", "the project: its LUT input 'x' is unknown", |v, _x| v["color"]["defaults"]["lut_input"] = json!("x"), |p, _x| p.color.defaults.lut_input == "x");
    case!("color.id", "the project: its camera rule 'zlog' is unknown, it has no effect", |v, _x| v["camera_rules"][0]["match"] = json!("zlog"), |p, _x| p.camera_rules[0].matches == "zlog");
    case!("color.id", "its colour space 'qlog' is unknown, Rec.709 Gamma 2.4 stands in for it", |v, x| v["media"][x.m.to_string()]["color_space_override"] = json!("qlog"), |p, x| p.media[&x.m].color_space() == "qlog");
    case!("color.id", "its colour space 'qlog' is unknown, Rec.709 Gamma 2.4 stands in for it", |v, x| x.clip(v, 0)["input"] = json!({"space": "qlog", "full": true}), |p, x| clip(p, x.a).unwrap().input.space == "qlog" && clip(p, x.a).unwrap().input.full == Some(true));
    case!("color.id", "its LUT output 'x' is unknown", |v, x| v["media"][x.m.to_string()]["pipeline"] = json!({"mode": "lut", "lut_output": "x"}), |p, x| p.media[&x.m].pipeline.lut_output == "x");
    case!("color.id", "its LUT input 'x' is unknown", |v, x| x.clip(v, 0)["grade"]["pipeline"] = json!({"mode": "lut", "lut_input": "x"}), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().pipeline.lut_input == "x");
    case!("color.id", "its input colour space 'x' is unknown, the space it works in stands in for it, here and in 1 more", |v, x| {
        let n = &mut x.clip(v, 0)["grade"]["nodes"][1];
        (n["type"], n["params"]) = (json!("transform"), json!({"in_space": "x"}));
        let c = x.clip(v, 0);
        c["fx"][0]["kind"] = json!("color_space_transform");
        c["fx"][0]["params"] = json!({"in_space": "x"});
    }, |p, x| clip(p, x.a).unwrap().fx[0].params.text("in_space") == "x");
    case!("color.own", "2 colour spaces that it carried were none or stood there twice: a@1, b", |v, _x| v["spaces"] = json!([{"id": "a@1", "def": {"id": "a"}}, {"id": "a@1", "def": {"id": "a"}}, {"id": "b", "def": {}}]), |p, _x| p.spaces.len() == 1 && p.spaces[0].id == "a@1");
    case!("color.own", "1 colour spaces that it carried were none", |v, _x| v["spaces"] = json!([{"id": "a@1", "def": {"id": "x".repeat(20_000)}}, {"id": "b@2", "def": {"id": "b"}}]), |p, _x| p.spaces.len() == 1 && p.spaces[0].id == "b@2");
    case!("color.own", "it carried 300 colour spaces, 256 of them are kept", |v, _x| v["spaces"] = json!((0..300).map(|i| json!({"id": format!("a@{i}"), "def": {}})).collect::<Vec<_>>()), |p, _x| p.spaces.len() == 256);
    case!("project.active", "'T' is the open timeline", |v, x| v["active_sequence"] = json!(9999), |p, x| p.active_sequence == x.s);
    case!("project.active", "'T' is the open timeline", |v, x| v["active_sequence"] = json!(0), |p, x| p.active_sequence == x.s);
    case!("bin.place", "lay in itself", |v, x| { let id = v["bins"][1]["id"].clone(); v["bins"][0]["parent"] = id }, |p, _x| p.bins.iter().any(|b| b.parent == 0));
    case!("bin.place", "lay in a bin that is not there", |v, x| v["bins"][1]["parent"] = json!(777), |p, _x| p.bins[1].parent == 0);
    case!("bin.place", "'graph': its bin is not there", |v, x| x.in_graph(v)["bin"] = json!(777), |p, x| p.comps[&x.graph].bin == 0);
    case!("bin.place", "its bin is not there", |v, x| v["media"]["1"]["bin"] = json!(777), |p, x| p.media[&x.m].bin == 0);
    case!("bin.place", "timeline 6 'T': its bin is not there", |v, x| x.tl(v)["bin"] = json!(777), |p, x| p.sequences[&x.s].bin == 0);
    // media
    case!("media.key", "was also called 4", |v, x| v["media"]["1"]["id"] = json!(4), |p, x| p.media[&x.m].id == x.m);
    case!("media.info", "size was 4000000000", |v, x| v["media"]["1"]["info"]["video"][0]["width"] = json!(4_000_000_000u32), |p, x| p.media[&x.m].info.video[0].width == 65536);
    case!("media.info", "number of channels was", |v, x| v["media"]["1"]["info"]["audio"][0]["channels"] = json!(u32::MAX), |p, x| p.media[&x.m].info.audio[0].channels == 1024);
    case!("media.info", "number of frames was", |v, x| v["media"]["1"]["info"]["video"][0]["frames"] = json!(i64::MAX), |p, x| p.media[&x.m].info.video[0].frames == 1_000_000_000_000);
    case!("media.info", "length was", |v, x| v["media"]["1"]["info"]["duration"] = json!(-5), |p, x| p.media[&x.m].info.duration == Time::ZERO);
    case!("media.info", "turned by 33", |v, x| v["media"]["1"]["info"]["video"][0]["rotation"] = json!(33), |p, x| p.media[&x.m].info.video[0].rotation == 0);
    case!("media.info", "its frame rate was", |v, x| v["media"]["1"]["info"]["video"][0]["rate"] = json!("1/100000"), |p, x| p.media[&x.m].info.video[0].rate == FrameRate::new(24, 1));
    case!("media.info", "streams of pictures", |v, x| { let a = v["media"]["1"]["info"]["video"][0].clone(); v["media"]["1"]["info"]["video"] = json!(vec![a; 300]) }, |p, x| p.media[&x.m].info.video.len() == 256);
    case!("media.values", "rating was 100", |v, x| v["media"]["1"]["rating"] = json!(100), |p, x| p.media[&x.m].rating == 5);
    case!("media.values", "was turned by 45 degrees by hand", |v, x| v["media"]["1"]["decode"] = json!({"turn": 45}), |p, x| p.media[&x.m].decode.turn == 0);
    case!("media.values", "exposure was", |v, x| v["media"]["1"]["exposure"] = json!(1e30), |p, x| p.media[&x.m].exposure == 100.0);
    case!("media.limit", "range of the subclip was empty", |v, x| v["media"]["1"]["limit"] = json!([9, 9]), |p, x| p.media[&x.m].limit.is_none());
    case!("media.transcript", "1 of its transcripts had words", |v, x| { let t = v["media"]["1"]["transcripts"][0].clone(); v["media"]["1"]["transcripts"] = json!([t, t]) }, |p, x| p.media[&x.m].transcripts.len() == 1 && p.media[&x.m].transcripts[0].words.len() == 2);
    case!("media.transcript", "1 of its transcripts", |v, x| v["media"]["1"]["transcripts"][0]["speakers"] = json!([{"n": 1, "name": "A"}, {"n": 1, "name": "B"}]), |p, x| p.media[&x.m].transcripts[0].speakers.len() == 1);
    case!("media.measured", "beats that do not follow each other", |v, _x| v["media"]["1"]["measured"] = json!([{"levels": "AAAA", "beats": [[900, 0], [100, 1]]}]), |p, x| p.media[&x.m].measured.is_empty());
    case!("media.measured", "measured twice", |v, _x| v["media"]["1"]["measured"] = json!([{"levels": "AAAA"}, {"levels": "BBBB"}]), |p, x| p.media[&x.m].measured.len() == 1 && p.media[&x.m].measured[0].levels == [0, 0, 0]);
    case!("media.eye", "its right eye, media 99999, is not in the project", |v, _x| v["media"]["1"]["right_eye"] = json!({"media": 99999, "offset": 0}), |p, x| p.media[&x.m].decode.right_eye.is_none());
    case!("media.seen", "a kind that was there twice", |v, _x| v["media"]["1"]["seen"] = json!([{"sights": [[0, 9, "EXIT", 0.5, "1 1 9 9"]]}, {"sights": []}]), |p, x| p.media[&x.m].seen.len() == 1 && p.media[&x.m].seen[0].sights.len() == 1);
    case!("media.seen", "places or times that cannot be", |v, _x| v["media"]["1"]["seen"] = json!([{"kind": "things", "sights": [[0, 9, "dog", 0.5, "1 1 9 9"], [5, 5, "cat", 0.5, "1 1 9 9"], [0, 9, "fox", 0.5, "1 1 0 0"]]}]), |p, x| p.media[&x.m].seen[0].sights.len() == 1);
    case!("project.writing", "stood there twice", |v, _x| v["writing"] = json!({"words": ["Pounce", "pounce", " "], "fonts": ["Menlo", "menlo"]}), |p, _x| p.writing.words == ["Pounce"] && p.writing.fonts == ["Menlo"]);
    case!("project.scores", "notes that cannot be", |v, _x| v["scores"] = json!([{"id": 7001, "name": "s", "notes": [[0, 5, 200, 60, 100], [0, 5, 1, 60, 100]], "controls": [[-5, 0, 1, 1]]}]), |p, _x| p.scores.len() == 1 && p.scores[0].notes.len() == 1 && p.scores[0].controls.is_empty());
    case!("media.marks", "in and out points were impossible", |v, x| v["media"]["1"]["mark_out"] = json!(5), |p, x| p.media[&x.m].mark_in.is_none() && p.media[&x.m].mark_out.is_none());
    case!("groups.count", "2001 grade groups", |v, x| v["groups"] = json!((0..2001).map(|i| json!({"id": 5000 + i, "name": "g"})).collect::<Vec<_>>()), |_p, _x| true);
    // timelines
    case!("timeline.rate", "its frame rate was 29733/1000, it is 29.97", |v, x| x.tl(v)["rate"] = json!("29733/1000"), |p, x| p.sequences[&x.s].rate == FrameRate::new(30000, 1001));
    case!("timeline.rate.unknown", "timeline 6 'T': its frame rate is 777/1", |v, x| x.tl(v)["rate"] = json!("777/1"), |_p, _x| true);
    case!("timeline.size", "was 1920000x1080, it is 16384x1080", |v, x| x.tl(v)["width"] = json!(1_920_000), |p, x| p.sequences[&x.s].width == 16384);
    case!("timeline.size", "was 1919x1080, it is 1918x1080", |v, x| x.tl(v)["width"] = json!(1919), |p, x| p.sequences[&x.s].width == 1918);
    case!("timeline.size", "was 0x1080, it is 1920x1080", |v, x| x.tl(v)["width"] = json!(0), |p, x| p.sequences[&x.s].width == 1920);
    case!("timeline.pixels", "columns of 4x3", |v, x| x.tl(v)["pixels"] = json!({"columns": 10, "num": 4, "den": 3}), |p, x| p.sequences[&x.s].pixels.is_some_and(|q| q.seen().abs_diff(p.sequences[&x.s].width) <= 2));
    case!("timeline.pixels", "they are square", |v, x| x.tl(v)["pixels"] = json!({"columns": 1440, "num": 4, "den": 0}), |p, x| p.sequences[&x.s].pixels.is_none());
    case!("project.defaults", "the pixels of new timelines", |v, _x| v["default_pixels"] = json!({"columns": 7, "num": 90, "den": 1}), |p, _x| p.default_pixels.is_none());
    case!("timeline.settings", "scaling was 9", |v, x| x.tl(v)["scaling"] = json!(9), |p, x| p.sequences[&x.s].scaling == 3);
    case!("timeline.settings", "display peak was", |v, x| x.tl(v)["peak_nits"] = json!(1e9), |p, x| p.sequences[&x.s].peak_nits == Some(10_000.0));
    case!("timeline.settings", "loudness target was", |v, x| x.tl(v)["loudness"] = json!(5), |p, x| p.sequences[&x.s].loudness == Some(0.0));
    case!("timeline.settings", "true peak limit was", |v, x| x.tl(v)["true_peak"] = json!(-90), |p, x| p.sequences[&x.s].true_peak == Some(-24.0));
    case!("timeline.sample_rate", "its sample rate was 4000000000", |v, x| x.tl(v)["sample_rate"] = json!(4_000_000_000u32), |p, x| p.sequences[&x.s].sample_rate == 48000);
    case!("timeline.start", "first timecode was", |v, x| x.tl(v)["start_tc"] = json!(i64::MIN), |p, x| p.sequences[&x.s].start_tc == Time(-(i64::MAX / 4)));
    case!("timeline.marks", "in and out points were impossible", |v, x| x.tl(v)["mark_in"] = json!(f(61).0), |p, x| p.sequences[&x.s].mark_in.is_none());
    case!("timeline.markers", "markers were not in order", |v, x| x.tl(v)["markers"][0]["t"] = json!(f(95).0), |p, x| p.sequences[&x.s].markers.is_sorted_by_key(|m| m.t));
    case!("timeline.markers", "marker 'one': time was", |v, x| x.tl(v)["markers"][0]["t"] = json!(-4), |p, x| p.sequences[&x.s].markers[0].t == Time::ZERO);
    case!("timeline.markers", "marker 'one': length was", |v, x| x.tl(v)["markers"][0]["dur"] = json!(i64::MAX), |p, x| p.sequences[&x.s].markers[0].dur.0 == i64::MAX / 4);
    // tracks
    case!("timeline.comments", "comments stood at impossible times", |v, x| x.tl(v)["comments"][0]["t"] = json!(-5), |p, x| p.sequences[&x.s].comments[0].t == Time::ZERO && p.sequences[&x.s].comments[0].text == "darker");
    case!("trims", "trims that move, or are there twice", |v, x| x.tl(v)["trims"] = json!([{"target": "SDR"}, {"target": "SDR"}, {"target": ""}]), |p, x| p.sequences[&x.s].trims.len() == 1 && p.sequences[&x.s].trims[0].target == "SDR");
    case!("timeline.guides", "guides that lie far outside", |v, x| x.tl(v)["guides"] = json!([{"upright": true, "at": 0.25}, {"at": 1e9}]), |p, x| p.sequences[&x.s].guides.len() == 1 && p.sequences[&x.s].guides[0].at == 0.25);
    case!("project.fields", "fields of one's own without a name", |v, _x| v["media_fields"] = json!([{"name": "unit"}, {"name": " "}, {"name": "unit", "kind": "number"}]), |p, _x| p.media_fields.len() == 1 && p.media_fields[0].name == "unit");
    case!("timeline.mixer", "1 connections of its mixer", |v, x| { let id = x.tl(v)["buses"][0]["id"].clone(); x.tl(v)["buses"][0]["feed"] = json!({"out": id}) }, |p, x| p.sequences[&x.s].buses[0].feed.out == 0 && p.sequences[&x.s].audio[0].feed.out != 0);
    case!("timeline.mixer", "1 connections of its mixer were impossible", |v, x| x.track(v, "audio")["feed"]["out"] = json!(777), |p, x| p.sequences[&x.s].audio[0].feed.out == 0 && p.sequences[&x.s].audio[0].feed.sends.len() == 1);
    case!("track.count", "1001 tracks", |v, x| { let t = json!({"kind": "video"}); let l = x.tl(v)["video"].as_array_mut().unwrap(); while l.len() < 1001 { l.push(t.clone()) } }, |_p, _x| true);
    case!("track.kind", "was filed as another kind", |v, x| x.track(v, "audio")["kind"] = json!("video"), |p, x| p.sequences[&x.s].audio[0].kind == TrackKind::Audio);
    case!("track.height", "height was", |v, x| x.track(v, "video")["height"] = json!(-1.0), |p, x| p.sequences[&x.s].video[0].height == 0.0);
    // clips
    case!("clip.order", "its clips were not in order", |v, x| x.track(v, "video")["clips"].as_array_mut().unwrap().reverse(), |p, x| p.sequences[&x.s].video[0].clips.len() == 4);
    case!("clip.place", "what lay before 0 is cut off", |v, x| x.clip(v, 0)["start"] = json!(-f(10).0), |p, x| { let c = clip(p, x.a).unwrap(); (c.start, c.dur, c.key_origin) == (Time::ZERO, f(90), f(10)) });
    case!("clip.place", "behind everything", |v, x| x.clip(v, 0)["start"] = json!(i64::MAX / 2), |p, x| on_track(p, x.s, x.a).as_deref() == Some("Recovered") && clip(p, x.a).unwrap().dur == f(100));
    case!("clip.place", "behind everything", |v, x| x.clip(v, 0)["start"] = json!(i64::MIN), |p, x| on_track(p, x.s, x.a).as_deref() == Some("Recovered"));
    case!("clip.place", "ends at the limit", |v, x| { x.clip(v, 3)["start"] = json!(3_600_000 * FLICKS - f(10).0) }, |p, x| p.sequences[&x.s].duration() <= Time::SECOND * 3_600_000);
    case!("clip.place.full", "do not fit behind the others", |v, x| { x.clip(v, 0)["start"] = json!(i64::MAX / 2); x.clip(v, 3)["start"] = json!(3_600_000 * FLICKS - f(1000).0) }, |_p, _x| true);
    case!("clip.length", "its length was 0:00:00.000", |v, x| x.clip(v, 0)["dur"] = json!(0), |p, x| clip(p, x.a).unwrap().dur == f(1));
    case!("clip.length", "its length was", |v, x| x.clip(v, 0)["dur"] = json!(i64::MAX), |p, x| on_track(p, x.s, x.a).as_deref() == Some("Recovered") && p.sequences[&x.s].video[0].clips.len() == 3);
    case!("clip.grid", "lay between two frames", |v, x| x.clip(v, 1)["start"] = json!(f(100).0 + 5), |p, x| p.sequences[&x.s].video[0].clips[1].start == f(100));
    case!("clip.overlap", "lay over the clip before it", |v, x| x.clip(v, 1)["start"] = json!(f(50).0), |p, x| p.sequences[&x.s].video.last().unwrap().name == "Recovered" && p.sequences[&x.s].video[0].clips.len() == 3);
    case!("clip.overlap.many", "clips lie over each other", |v, x| { let c = x.clip(v, 0).clone(); x.track(v, "video")["clips"] = json!(vec![c; 1200]) }, |_p, _x| true);
    case!("clip.speed", "its speed was -2, it runs backwards", |v, x| x.clip(v, 0)["speed"] = json!(-2.0), |p, x| { let c = clip(p, x.a).unwrap(); c.speed == 2.0 && c.reverse });
    case!("clip.speed", "its speed was 0", |v, x| x.clip(v, 0)["speed"] = json!(0.0), |p, x| clip(p, x.a).unwrap().speed == 1.0);
    case!("clip.speed", "speed was 1000000", |v, x| x.clip(v, 0)["speed"] = json!(1e6), |p, x| clip(p, x.a).unwrap().speed == 100.0);
    case!("clip.source", "source in was", |v, x| x.clip(v, 0)["src_in"] = json!(-9), |p, x| clip(p, x.a).unwrap().src_in == Time::ZERO);
    case!("clip.source", "origin of keyframes was", |v, x| x.clip(v, 0)["key_origin"] = json!(i64::MIN), |p, x| clip(p, x.a).unwrap().key_origin.0 == -(i64::MAX / 4));
    case!("clip.ramp", "points of its speed ramp", |v, x| x.clip(v, 1)["remap"].as_array_mut().unwrap().reverse(), |p, x| p.sequences[&x.s].video[0].clips[1].remap.is_sorted_by_key(|r| r.t));
    case!("clip.ramp", "points of its speed ramp", |v, x| x.clip(v, 1)["remap"][0]["src"] = json!(-7), |p, x| p.sequences[&x.s].video[0].clips[1].remap.len() == 1);
    case!("clip.fades", "its fades did not fit", |v, x| x.clip(v, 0)["fade_in"] = json!(f(500).0), |p, x| { let c = clip(p, x.a).unwrap(); c.fade_in == c.dur && c.fade_out == Time::ZERO });
    case!("clip.fades", "its fades did not fit", |v, x| x.clip(v, 0)["fade_out"] = json!(-1), |p, x| clip(p, x.a).unwrap().fade_out == Time::ZERO);
    case!("clip.transition", "had no possible length", |v, x| x.clip(v, 1)["head"]["dur"] = json!(0), |p, x| p.sequences[&x.s].video[0].clips[1].head.is_none());
    case!("clip.transition", "place of its transition was 9", |v, x| x.clip(v, 1)["head"]["align"] = json!(9.0), |p, x| p.sequences[&x.s].video[0].clips[1].head.as_ref().unwrap().align == 1.0);
    case!("clip.transition", "did not fit, they are shorter", |v, x| x.clip(v, 1)["head"]["dur"] = json!(f(9000).0), |p, x| p.sequences[&x.s].video[0].clips[1].head.as_ref().unwrap().dur <= f(200));
    case!("clip.markers", "time was", |v, x| x.clip(v, 0)["markers"][0]["t"] = json!(i64::MAX), |p, x| clip(p, x.a).unwrap().markers[0].t.0 == i64::MAX / 4);
    case!("marker.shapes", "shapes that cannot be drawn", |v, x| x.at(v, x.s)["markers"][0]["shapes"] = json!([{"kind": "line", "points": [[0.1, 0.1], [0.2, 0.2]]}, {"kind": "line", "points": [[0.5, 0.5]]}]), |p, x| p.sequences[&x.s].markers[0].shapes.len() == 1);
    case!("clip.chapters", "it was a chapter", |v, x| x.clip(v, 0)["markers"][0]["chapter"] = json!({"title": "x"}), |p, x| clip(p, x.a).unwrap().markers[0].chapter.is_none());
    case!("clip.cues", "it was a cue of ADR", |v, x| x.clip(v, 0)["markers"][0]["cue"] = json!({"character": "Anna"}), |p, x| clip(p, x.a).unwrap().markers[0].cue.is_none());
    case!("timeline.markers", "picture was", |v, x| x.at(v, x.s)["markers"][0]["chapter"] = json!({"thumb": i64::MIN}), |p, x| p.sequences[&x.s].markers[0].chapter.as_ref().unwrap().thumb.0 == -(i64::MAX / 4));
    case!("clip.media", "media 555 is not in the file", |v, x| x.clip(v, 0)["media"] = json!(555), |p, x| { let c = clip(p, x.a).unwrap(); p.media[&c.media].offline && p.media[&c.media].name == "clip1.mov" });
    case!("clip.timeline", "timeline 555 is not in the file", |v, x| x.at(v, x.comp)["sequence"] = json!(555), |p, x| p.sequences[&clip(p, x.comp).unwrap().sequence].name == "Missing: nested");
    case!("clip.loop", "contained itself", |v, x| { let id = x.s; let c = x.at(v, x.inner)["video"][0]["clips"][0].as_object_mut().unwrap(); c.insert("kind".into(), json!("compound")); c.insert("sequence".into(), json!(id)); }, |p, x| p.sequences[&x.inner].video[0].clips[0].sequence != x.s);
    case!("clip.loop", "contained itself", |v, x| { let id = x.inner; let c = x.at(v, x.inner)["video"][0]["clips"][0].as_object_mut().unwrap(); c.insert("kind".into(), json!("compound")); c.insert("sequence".into(), json!(id)); }, |p, x| p.sequences[&x.inner].video[0].clips[0].sequence != x.inner);
    case!("clip.deep", "timelines lie in each other 70 deep", |v, x| deep(v, 70), |_p, _x| true);
    case!("clip.loop", "contained itself through 'T'", |v, x| x.in_graph(v)["nodes"][0]["sequence"] = json!(x.s), |p, x| { let n = p.comps[&x.graph].nodes[0].sequence; n != x.s && p.sequences[&n].name == "Missing: T" });
    case!("clip.take", "showed take 8 of 2", |v, x| x.clip(v, 1)["take"] = json!(7), |p, x| p.sequences[&x.s].video[0].clips[1].take == 0);
    case!("clip.take", "1 of its takes", |v, x| x.clip(v, 1)["takes"][1]["speed"] = json!(-3.0), |p, x| p.sequences[&x.s].video[0].clips[1].takes[1].speed == 1.0);
    case!("clip.runs", "1 of its looks of characters", |v, x| x.clip(v, 0)["runs"] = json!([{"from": 0, "to": 3, "size": 900.0}, {"from": 0, "to": 2, "weight": 700.0}]), |p, x| clip(p, x.a).unwrap().runs.len() == 1);
    case!("clip.comp", "composition 777 is not in the file: 1 clip(s)", |v, x| x.clip(v, 1)["fx"][0]["comp"] = json!(777), |p, _x| p.comps[&777].name == "Missing: clip1.mov");
    case!("comp", "was also called 4", |v, x| x.in_graph(v)["id"] = json!(4), |p, x| p.comps[&x.graph].id == x.graph);
    case!("comp", "'graph': 1 of its nodes, wires", |v, x| x.in_graph(v)["nodes"][1]["inputs"] = json!([777]), |p, x| p.comps[&x.graph].nodes[1].inputs.is_empty() && p.comps[&x.graph].nodes.len() == 2);
    case!("comp", "1 of its nodes, wires or published", |v, x| { let o = x.in_graph(v)["published"][0].clone(); x.in_graph(v)["published"] = json!([o, o]) }, |p, x| p.comps[&x.graph].published.len() == 1);
    case!("comp", "mix of a LUT was 7", |v, x| x.in_graph(v)["nodes"][0]["lut_mix"] = json!(7.0), |p, x| p.comps[&x.graph].nodes[0].lut_mix == 1.0);
    case!("clip.angle", "showed angle 8, the last one is 2", |v, x| x.at(v, x.mc)["angle"] = json!(7), |p, x| clip(p, x.mc).unwrap().angle == 1);
    case!("clip.group", "its grade group is not there", |v, x| x.clip(v, 0)["group"] = json!(555), |p, x| clip(p, x.a).unwrap().group == 0);
    case!("clip.link", "its linked clip is not there", |v, x| x.track(v, "audio")["clips"][0]["link"] = json!(0), |p, x| clip(p, x.a).unwrap().link == 0);
    case!("clip.link", "was linked to another timeline", |v, x| { let l = x.clip(v, 0)["link"].clone(); for k in ["video", "audio"] { x.at(v, x.inner)[k][0]["clips"][0]["link"] = l.clone() } }, |p, x| {
        let link = |s: Id, k: TrackKind| p.sequences[&s].list(k)[0].clips[0].link;
        link(x.inner, TrackKind::Video) == link(x.inner, TrackKind::Audio) && link(x.s, TrackKind::Video) != link(x.inner, TrackKind::Video)
    });
    case!("clip.stabilise", "settings of its stabilisation", |v, x| x.clip(v, 0)["stabilization"]["max_zoom"] = json!(1e9), |p, x| clip(p, x.a).unwrap().stabilization.as_ref().unwrap().max_zoom == 1.2);
    // grades
    case!("grade.wires", "was connected to node 999", |v, x| x.at(v, x.node)["inputs"] = json!([999]), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().node(x.node).unwrap().inputs == [0]);
    case!("grade.wires", "had 5 inputs, it has 1", |v, x| x.at(v, x.node)["inputs"] = json!([0, 0, 0, 0, 0]), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().node(x.node).unwrap().inputs.len() == 1);
    case!("grade.compound", "which is no compound node", |v, x| x.at(v, x.node)["inside"] = json!(x.node), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().node(x.node).unwrap().inside == 0);
    case!("grade.circle", "read itself", |v, x| x.at(v, x.node)["inputs"] = json!([x.node]), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().node(x.node).unwrap().inputs == [0]);
    case!("grade.values", "place in the graph was", |v, x| x.at(v, x.node)["pos"] = json!([1e20, 0.0]), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().node(x.node).unwrap().pos[0] == 1e6);
    case!("grade.values", "points of a curve were not in order", |v, x| x.at(v, x.node)["curves"]["y"].as_array_mut().unwrap().reverse(), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().node(x.node).unwrap().curves.y[0][0] == 0.0);
    case!("grade.values", "points of a curve were impossible", |v, x| x.at(v, x.node)["curves"]["y"][1] = json!([1e20, 0.0]), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().node(x.node).unwrap().curves.y.iter().all(|c| c[0] <= 1000.0));
    case!("grade.values", "its outline was impossible", |v, x| x.at(v, x.node)["windows"][0]["points"][0] = json!([1e20, 0.0]), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().node(x.node).unwrap().windows[0].points[0][0] == 1000.0);
    case!("grade.values", "what it follows was impossible", |v, x| x.at(v, x.node)["windows"][0]["outline"]["size"] = json!(u32::MAX), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().node(x.node).unwrap().windows[0].outline.as_ref().unwrap().size == 16384);
    // parameters
    case!("param.links", "clip 11 'clip1.mov': opacity followed itself", |v, x| x.clip(v, 1)["video"]["opacity"] = json!({"link": "@clip.opacity"}), |p, x| !p.sequences[&x.s].video[0].clips[1].video.has_links());
    case!("param.form", "held another kind of value", |v, x| x.clip(v, 0)["video"]["rotation"] = json!("left"), |p, x| clip(p, x.a).unwrap().video.is_default("rotation"));
    case!("param.form", "position had 1 numbers, it has 2: the others are the usual ones", |v, x| x.clip(v, 0)["video"]["position"] = json!(7), |p, x| clip(p, x.a).unwrap().video.find("position").unwrap().v[..2] == [7.0, 0.0]);
    case!("param.form", "gain had 2 numbers, it has 4: the others are the usual ones", |v, x| x.at(v, x.node)["params"]["gain"] = json!([0.5, 0.5]), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().nodes[0].params.find("gain").unwrap().v == [0.5, 0.5, 1.0, 1.0]);
    case!("param.form", "had 3 numbers, it has 2", |v, x| x.clip(v, 0)["video"]["position"] = json!([1, 2, 3]), |p, x| clip(p, x.a).unwrap().video.find("position").unwrap().comps == 2);
    case!("param.value", "had keyframes outside its limits", |v, x| x.clip(v, 0)["video"]["opacity"] = json!({"k": [[0, 10], [f(9).0, 4000]]}), |p, x| clip(p, x.a).unwrap().video.keys("opacity").unwrap()[1].v[0] == 100.0);
    case!("param.value", "rotation was", |v, x| x.clip(v, 0)["video"]["rotation"] = json!(1e20), |p, x| clip(p, x.a).unwrap().video.find("rotation").unwrap().v[0] < 1e10);
    case!("param.value", "blend was 900, it is 0", |v, x| x.clip(v, 0)["video"]["blend"] = json!(900), |p, x| clip(p, x.a).unwrap().video.find("blend").unwrap().v[0] == 0.0);
    case!("param.keys", "keyframes were not in order", |v, x| x.clip(v, 0)["video"]["opacity"]["k"].as_array_mut().unwrap().reverse(), |p, x| clip(p, x.a).unwrap().video.keys("opacity").unwrap().len() == 2);
    case!("param.keys", "'clip1.mov': grade.nodes.0.params.exposure: its keyframes", |v, x| x.at(v, x.node)["params"]["exposure"] = json!({"k": [[90, 1], [5, 0.2]]}), |p, x| clip(p, x.a).unwrap().grade.as_ref().unwrap().nodes[0].params.keys("exposure").unwrap()[0].t.0 == 5);
    case!("param.keys", "keyframes at impossible times", |v, x| x.clip(v, 0)["video"]["opacity"]["k"][1][0] = json!(i64::MAX), |p, x| clip(p, x.a).unwrap().video.keys("opacity").unwrap().len() == 1);
    c
}
/// A chain of n timelines in each other.
fn deep(v: &mut Value, n: u64) {
    let seqs = v["sequences"].as_object_mut().unwrap();
    for i in 0..=n {
        let id = 5000 + 4 * i;
        let clip = if i < n { json!({"id": id + 2, "kind": "compound", "sequence": id + 4, "name": "x", "start": 0, "dur": f(10).0}) } else { json!({"id": id + 2, "kind": "adjustment", "name": "x", "start": 0, "dur": f(10).0}) };
        seqs.insert(id.to_string(), json!({"id": id, "name": format!("deep {i}"), "rate": "24", "width": 1920, "height": 1080, "sample_rate": 48000, "video": [{"id": id + 1, "kind": "video", "name": "", "clips": [clip]}], "audio": []}));
    }
    v["next_id"] = json!(5000 + 4 * n + 10);
}
fn notes(p: &Project) -> String { p.foreign.notes.join("\n") }

#[test]
fn every_rule_holds_and_is_needed() {
    let x = Full::new();
    let cases = cases();
    let mut failed: Vec<String> = vec![];
    let mut check = |cond: bool, what: String| if !cond { failed.push(what) };
    for (rule, outcome, _) in RULES {
        // sizes and texts have tests of their own
        assert!(cases.iter().any(|c| c.0 == *rule) || ["file.size", "file.twice"].contains(rule), "no case for {rule}");
        for (_, say, change, holds) in cases.iter().filter(|c| c.0 == *rule) {
            let mut v = x.v.clone();
            change(&mut v, &x);
            let refused = *outcome == Outcome::Refused;
            let kept = *outcome == Outcome::Kept;
            let right = |r: &Result<Project>| match r {
                Err(e) => refused && e.to_string().contains(say),
                Ok(p) => !refused && notes(p).contains(say) && holds(p, &x) && sound(p).is_empty(),
            };
            let r = open(&v);
            let shown = match &r { Ok(p) => format!("{}\n{:?}", notes(p), sound(p)), Err(e) => format!("{e:#}") };
            check(right(&r), format!("{rule} '{say}':\n{shown}"));
            // once is enough, and the second time the bytes stay
            if let Ok(p) = &r {
                let bytes = project_bytes(p, None).unwrap();
                let again = project_from_str(&bytes, None).unwrap();
                check(if kept { notes(&again).contains(say) } else { again.foreign.notes.is_empty() }, format!("{rule} '{say}': {}", notes(&again)));
                check(project_bytes(&again, None).unwrap() == bytes, format!("{rule} '{say}': other bytes"));
                // nothing but what was damaged is another: every clip is still there
                let n = |p: &Project| p.sequences.values().flat_map(|s| s.tracks()).map(|t| t.clips.len()).sum::<usize>();
                let cut_out = ["file.missing", "timeline.lost"].contains(rule);
                check(cut_out || n(p) >= n(&x.p), format!("{rule} '{say}': {} of {} clips", n(p), n(&x.p)));
            }
            let off = std::panic::catch_unwind(|| without(rule, || open(&v)));
            check(off.is_err() || !right(&off.unwrap()), format!("{rule} '{say}': the test does not need the rule"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n---\n"));
}
/// A timeline with the id of another object gets its own, and everything that shows it follows: clips, takes, loaders of compositions.
#[test]
fn what_gets_another_id_is_followed() {
    let x = Full::new();
    let mut v = x.v.clone();
    let o = v["sequences"].as_object_mut().unwrap().remove(&x.inner.to_string()).unwrap();
    v["sequences"]["1"] = o;
    v["sequences"]["1"]["id"] = json!(1);
    x.at(&mut v, x.comp)["sequence"] = json!(1);
    x.in_graph(&mut v)["nodes"][0]["sequence"] = json!(1);
    x.clip(&mut v, 1)["takes"][1] = json!({"kind": "compound", "sequence": 1, "dur": f(20).0});
    let p = open(&v).unwrap();
    let new = p.sequences.values().find(|s| s.name == "nested").unwrap().id;
    assert!(new != 1 && p.media[&1].id == 1, "{}", notes(&p));
    assert_eq!(clip(&p, x.comp).unwrap().sequence, new);
    assert_eq!(p.comps[&x.graph].nodes[0].sequence, new);
    let t = &p.sequences[&x.s].video[0].clips[1].takes[1];
    assert_eq!(t.sequence, new, "{t:?}");
    assert!(sound(&p).is_empty());
}
#[test]
fn valid_files_stay_as_they_are() {
    let x = Full::new();
    let text = project_bytes(&x.p, None).unwrap();
    for text in [text.clone(), serde_json::to_string(&x.v).unwrap()] {
        let p = project_from_str(&text, None).unwrap();
        assert_eq!((p.foreign.notes.clone(), sound(&p)), (vec![], vec![]));
        assert_eq!(project_bytes(&p, None).unwrap(), project_bytes(&x.p, None).unwrap());
    }
    assert_eq!(serde_json::to_string_pretty(&x.v).unwrap(), text, "byte for byte");
    // sound may lie between two frames (imports, multicams of several devices)
    let mut v = x.v.clone();
    x.at(&mut v, x.sound)["start"] = json!(7);
    x.at(&mut v, x.sound)["dur"] = json!(f(100).0 - 20);
    let p = open(&v).unwrap();
    assert!(p.foreign.notes.is_empty() && clip(&p, x.sound).unwrap().start == Time(7), "{}", notes(&p));
    // so may everything that edits and several generations of them leave
    for p in [Project::default(), { let mut p = x.p.clone(); p.sequences.clear(); p.active_sequence = 0; p }] {
        let text = project_bytes(&p, None).unwrap();
        let q = project_from_str(&text, None).unwrap();
        assert!(q.foreign.notes.is_empty() && project_bytes(&q, None).unwrap() == text, "{}", notes(&q));
    }
}
#[test]
fn newer_files_keep_values_beyond_the_limits_of_this_version() {
    let x = Full::new();
    let mut v = x.v.clone();
    x.clip(&mut v, 0)["video"]["opacity"] = json!(150);
    x.clip(&mut v, 0)["video"]["blend"] = json!(900);
    v["minor"] = json!(FORMAT_MINOR + 1);
    let p = open(&v).unwrap();
    let c = clip(&p, x.a).unwrap();
    assert_eq!((c.video.find("opacity").unwrap().v[0], c.video.float(schemas::clip_video(), "opacity", Time::ZERO)), (150.0, 100.0));
    assert!(p.foreign.notes.len() == 1 && notes(&p).contains("newer"), "{}", notes(&p));
    v["minor"] = json!(FORMAT_MINOR);
    assert!(notes(&open(&v).unwrap()).contains("opacity was 150, it is 100"));
}
#[test]
fn keys_that_stand_twice_are_said() {
    let x = Full::new();
    let text = project_bytes(&x.p, None).unwrap();
    let bad = text.replacen("\"name\": \"T\",", "\"name\": \"S\", \"name\": \"T\",", 1);
    assert_ne!(text, bad);
    let p = project_from_str(&bad, None).unwrap();
    assert!(p.sequences[&x.s].name == "T" && notes(&p).contains("object 6 'T': name stands in the file several times"), "{}", notes(&p));
    let p = without("file.twice", || project_from_str(&bad, None)).unwrap();
    assert!(p.foreign.notes.is_empty());
    // what is filed by a key, and parameters
    let m = serde_json::to_string(&x.v["media"]["1"]).unwrap();
    for (from, to, say) in [
        ("\"media\": {", format!("\"media\": {{ \"1\": {},", m.replace("clip1.mov", "lost.mov")), "the project: media.1 stands"),
        ("\"opacity\": {", "\"opacity\": 7, \"opacity\": {".to_string(), "'clip1.mov': video.opacity stands"),
    ] {
        let bad = text.replacen(from, &to, 1);
        assert_ne!(text, bad);
        let p = project_from_str(&bad, None).unwrap();
        assert!(notes(&p).contains(say) && project_bytes(&p, None).unwrap() == text, "{}", notes(&p));
    }
}
#[test]
fn the_failing_seeds_open() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/damaged");
    let mut n = 0;
    for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "pounce")) {
        let p = load_project(&f).unwrap();
        let left = sound(&p);
        assert!(left.is_empty(), "{}: {left:?}", f.display());
        let text = project_bytes(&p, None).unwrap();
        assert_eq!(project_bytes(&project_from_str(&text, None).unwrap(), None).unwrap(), text, "{}", f.display());
        let said = notes(&p);
        let want = match f.file_stem().unwrap().to_str().unwrap() {
            "file-50-4899" => "was 1920000x1080, it is 16384x1080",
            "file-50-9888" => "had the id 18, which another object has",
            // sound between two frames is no damage
            _ => "",
        };
        assert!(said.contains(want), "{}: {said}", f.display());
        n += 1;
    }
    assert_eq!(n, 4);
}
/// Files that are small to write and large to open: they are refused or opened in a moment.
#[test]
fn hostile_files_take_a_moment() {
    let x = Full::new();
    let base = |v: &Value| v.to_string();
    let seq = |id: u64, clips: String, more: &str| format!("\"{id}\":{{\"id\":{id},\"name\":\"h\",\"rate\":\"24\",\"width\":1920,\"height\":1080,\"sample_rate\":48000,\"video\":[{{\"id\":{},\"kind\":\"video\",\"name\":\"\",\"clips\":[{clips}]}}],\"audio\":[]{more}}}", id + 1);
    let file = |seqs: Vec<String>, more: &str| format!("{{\"format\":\"pounce\",\"version\":1,\"next_id\":1,\"sequences\":{{{}}}{more}}}", seqs.join(","));
    let list = |n: u64, f: &dyn Fn(u64) -> String| (0..n).map(f).collect::<Vec<_>>().join(",");
    let node = |id: u64, inputs: String| format!("{{\"id\":{id},\"type\":\"layer\",\"inputs\":[{inputs}],\"pos\":[0,0]}}");
    let files: Vec<(&str, bool, String)> = vec![
        ("brackets", false, "[".repeat(1 << 20)),
        ("objects in objects", false, format!("{{\"format\":\"pounce\",\"version\":1,\"x\":{}1{}}}", "{\"a\":".repeat(100_000), "}".repeat(100_000))),
        ("millions of clips", false, file(vec![seq(5, "{},".repeat(4_200_000) + "{}", "")], "")),
        ("millions of values", false, file(vec![], &format!(",\"lut_dirs\":[{}1]", "1,".repeat(41_000_000)))),
        ("a chain of bins", true, file(vec![], &format!(",\"bins\":[{}]", list(60_000, &|i| format!("{{\"id\":{},\"parent\":{},\"name\":\"\"}}", i + 10, i + 9))))),
        ("a circle of bins", true, file(vec![], &format!(",\"bins\":[{}]", list(60_000, &|i| format!("{{\"id\":{},\"parent\":{},\"name\":\"\"}}", i + 10, (i + 1) % 60_000 + 10))))),
        ("bins with one id", true, file(vec![], &format!(",\"bins\":[{}]", list(60_000, &|_| "{\"id\":7,\"parent\":7,\"name\":\"\"}".into())))),
        ("clips over each other", false, file(vec![seq(5, list(30_000, &|i| format!("{{\"id\":{},\"kind\":\"adjustment\",\"name\":\"\",\"start\":0,\"dur\":{}}}", i + 10, f(10).0)), "")], "")),
        ("clips without length", true, file(vec![seq(5, list(30_000, &|i| format!("{{\"id\":{},\"kind\":\"adjustment\",\"name\":\"\",\"start\":{},\"dur\":0}}", i + 10, f(i as i64).0)), "")], "")),
        ("clips without a place", true, file(vec![seq(5, list(30_000, &|i| format!("{{\"id\":{},\"kind\":\"adjustment\",\"name\":\"\",\"start\":{},\"dur\":{}}}", i + 10, i64::MAX, f(1).0)), "")], "")),
        ("clips with one id", true, file(vec![seq(5, list(30_000, &|i| format!("{{\"id\":9,\"kind\":\"adjustment\",\"name\":\"\",\"start\":{},\"dur\":{}}}", f(i as i64).0, f(1).0)), "")], "")),
        ("missing media", true, file(vec![seq(5, list(30_000, &|i| format!("{{\"id\":{},\"kind\":\"media\",\"media\":{},\"name\":\"\",\"start\":{},\"dur\":{}}}", i + 10, i + 100_000, f(i as i64).0, f(1).0)), "")], "")),
        ("lone links", true, file(vec![seq(5, list(30_000, &|i| format!("{{\"id\":{},\"link\":{},\"kind\":\"adjustment\",\"name\":\"\",\"start\":{},\"dur\":{}}}", i + 10, i + 100_000, f(i as i64).0, f(1).0)), "")], "")),
        ("a chain of timelines", false, { let mut v = x.v.clone(); deep(&mut v, 20_000); base(&v) }),
        ("timelines that contain themselves", true, file((0..3000u64).map(|i| { let id = 10 + 4 * i; seq(id, format!("{{\"id\":{},\"kind\":\"compound\",\"sequence\":{id},\"name\":\"\",\"start\":0,\"dur\":{}}}", id + 2, f(1).0), "") }).collect(), "")),
        ("a circle of timelines", true, file((0..3000u64).map(|i| { let id = 10 + 4 * i; seq(id, format!("{{\"id\":{},\"kind\":\"compound\",\"sequence\":{},\"name\":\"\",\"start\":0,\"dur\":{}}}", id + 2, 10 + 4 * ((i + 50) % 3000), f(1).0), "") }).collect(), "")),
        ("a circle of nodes", true, file(vec![seq(5, format!("{{\"id\":7,\"kind\":\"adjustment\",\"name\":\"\",\"start\":0,\"dur\":{},\"grade\":{{\"nodes\":[{}],\"output\":10}}}}", f(1).0, list(40_000, &|i| node(i + 10, format!("{}", (i + 1) % 40_000 + 10)))), "")], "")),
        ("nodes that read everything", true, file(vec![seq(5, format!("{{\"id\":7,\"kind\":\"adjustment\",\"name\":\"\",\"start\":0,\"dur\":{},\"grade\":{{\"nodes\":[{}],\"output\":10}}}}", f(1).0, list(5_000, &|i| node(i + 10, list(32, &|k| format!("{}", (i * 31 + k * 977) % 5_000 + 10))))), "")], "")),
        ("windows of one id", true, file(vec![seq(5, format!("{{\"id\":7,\"kind\":\"adjustment\",\"name\":\"\",\"start\":0,\"dur\":{},\"grade\":{{\"nodes\":[{{\"id\":10,\"type\":\"corrector\",\"inputs\":[0],\"pos\":[0,0],\"windows\":[{}]}}],\"output\":10}}}}", f(1).0, list(60_000, &|_| "{\"id\":8,\"type\":\"circle\"}".into())), "")], "")),
        ("effects of one id", true, file(vec![seq(5, format!("{{\"id\":7,\"kind\":\"adjustment\",\"name\":\"\",\"start\":0,\"dur\":{},\"fx\":[{}]}}", f(1).0, list(60_000, &|_| "{\"id\":8,\"type\":\"glow\"}".into())), "")], "")),
        ("unknown fields", true, file(vec![seq(5, list(30_000, &|i| format!("{{\"id\":{},\"kind\":\"adjustment\",\"name\":\"\",\"start\":{},\"dur\":{},\"shimmer\":{i}}}", i + 10, f(i as i64).0, f(1).0)), "")], "")),
        ("unknown choices", true, file(vec![seq(5, list(20_000, &|i| format!("{{\"id\":{},\"kind\":\"hyper{i}\",\"name\":\"\",\"start\":{},\"dur\":{}}}", i + 10, f(i as i64).0, f(1).0)), "")], "")),
        ("no numbers", true, file(vec![seq(5, list(30_000, &|i| format!("{{\"id\":{},\"kind\":\"adjustment\",\"name\":\"\",\"start\":{},\"dur\":{},\"speed\":null}}", i + 10, f(i as i64).0, f(1).0)), "")], "")),
        ("keyframes", true, file(vec![seq(5, format!("{{\"id\":7,\"kind\":\"adjustment\",\"name\":\"\",\"start\":0,\"dur\":{},\"video\":{{\"opacity\":{{\"k\":[{}]}}}}}}", f(1).0, list(400_000, &|i| format!("[{},{}]", 400_000 - i, i))), "")], "")),
        ("nodes of one id in a composition", true, file(vec![], &format!(",\"comps\":{{\"7\":{{\"id\":7,\"name\":\"\",\"nodes\":[{}],\"output\":8}}}}", list(60_000, &|_| "{\"id\":8,\"type\":\"merge\",\"inputs\":[8,8],\"pos\":[0,0]}".into())))),
        ("names published twice", true, file(vec![], &format!(",\"comps\":{{\"7\":{{\"id\":7,\"name\":\"\",\"nodes\":[],\"output\":0,\"published\":[{}]}}}}", list(60_000, &|_| "{\"id\":\"x\",\"name\":\"\",\"node\":8,\"param\":\"size\"}".into())))),
        ("a chain of timelines through compositions", false, file((0..20_000u64).map(|i| { let id = 100_000 + 4 * i; seq(id, format!("{{\"id\":{},\"kind\":\"comp\",\"comp\":{},\"name\":\"\",\"start\":0,\"dur\":{}}}", id + 2, 300_000 + i, f(1).0), "") }).collect(), &format!(",\"comps\":{{{}}}", list(20_000, &|i| format!("\"{0}\":{{\"id\":{0},\"name\":\"\",\"nodes\":[{{\"id\":8,\"type\":\"timeline\",\"sequence\":{1},\"pos\":[0,0]}}],\"output\":8}}", 300_000 + i, 100_000 + 4 * (i + 1)))))),
        ("a circle of timelines through compositions", true, file((0..3000u64).map(|i| { let id = 100_000 + 4 * i; seq(id, format!("{{\"id\":{},\"kind\":\"comp\",\"comp\":{},\"name\":\"\",\"start\":0,\"dur\":{}}}", id + 2, 300_000 + i, f(1).0), "") }).collect(), &format!(",\"comps\":{{{}}}", list(3000, &|i| format!("\"{0}\":{{\"id\":{0},\"name\":\"\",\"nodes\":[{{\"id\":8,\"type\":\"timeline\",\"sequence\":{1},\"pos\":[0,0]}}],\"output\":8}}", 300_000 + i, 100_000 + 4 * ((i + 50) % 3000)))))),
        ("missing compositions", true, file(vec![seq(5, list(30_000, &|i| format!("{{\"id\":{},\"kind\":\"comp\",\"comp\":{},\"name\":\"\",\"start\":{},\"dur\":{}}}", i + 10, i + 100_000, f(i as i64).0, f(1).0)), "")], "")),
        ("links that follow themselves", true, file(vec![seq(5, list(20_000, &|i| format!("{{\"id\":{},\"kind\":\"title\",\"name\":\"\",\"start\":{},\"dur\":{},\"video\":{{\"opacity\":{{\"link\":\"@clip:{}.opacity\"}}}}}}", i + 10, f(i as i64).0, f(1).0, (i + 1) % 20_000 + 10)), "")], "")),
        ("compositions and links", true, file(vec![seq(5, list(5_000, &|i| format!("{{\"id\":{},\"kind\":\"comp\",\"comp\":{},\"name\":\"\",\"start\":{},\"dur\":{},\"video\":{{\"opacity\":{{\"link\":\"@clip.rotation\"}}}}}}", i + 10, i + 100_000, f(i as i64).0, f(1).0)), "")], &format!(",\"comps\":{{{}}}", list(5_000, &|i| format!("\"{0}\":{{\"id\":{0},\"name\":\"\",\"nodes\":[],\"output\":0}}", 100_000 + i))))),
        ("a circle of buses", true, file(vec![seq(5, String::new(), &format!(",\"buses\":[{}]", list(20_000, &|i| format!("{{\"id\":{},\"name\":\"\",\"feed\":{{\"out\":{}}}}}", i + 10, (i + 1) % 20_000 + 10))))], "")),
        ("sends of one id", true, file(vec![seq(5, String::new(), &format!(",\"buses\":[{{\"id\":10,\"name\":\"\"}},{{\"id\":11,\"name\":\"\",\"feed\":{{\"sends\":[{}]}}}}]", list(60_000, &|_| "{\"id\":7,\"bus\":10}".into())))], "")),
        ("one key many times", true, format!("{{\"format\":\"pounce\",\"version\":1,{}\"name\":\"x\"}}", "\"name\":\"y\",".repeat(200_000))),
        ("a long name", true, file(vec![seq(5, format!("{{\"id\":7,\"kind\":\"adjustment\",\"name\":\"{}\",\"start\":0,\"dur\":{}}}", "n".repeat(30 << 20), f(1).0), "")], "")),
    ];
    // a busy machine may take five times as long
    let patience = if cfg!(debug_assertions) { 20.0 } else { 8.0 };
    for (what, opens, text) in files {
        let t = Instant::now();
        let r = project_from_str(&text, None);
        let secs = t.elapsed().as_secs_f64();
        println!("{what}: {} KB, {:.2} s, {}", text.len() >> 10, secs, match &r { Ok(p) => format!("{} notes", p.foreign.notes.len()), Err(e) => format!("refused: {}", e.to_string().chars().take(110).collect::<String>()) });
        assert_eq!(r.is_ok(), opens, "{what}: {:?}", r.err().map(|e| format!("{e:#}").chars().take(300).collect::<String>()));
        assert!(secs < patience, "{what}: {secs:.1} s");
        if let Ok(p) = r {
            assert!(p.foreign.notes.len() < 400, "{what}: {} notes", p.foreign.notes.len());
            let left = sound(&p);
            assert!(left.is_empty(), "{what}: {left:?}");
            let t = Instant::now();
            let bytes = project_bytes(&p, None).unwrap();
            let again = project_from_str(&bytes, None).unwrap();
            assert_eq!(project_bytes(&again, None).unwrap(), bytes, "{what}");
            assert!(t.elapsed().as_secs_f64() < 2.0 * patience, "{what}: again {:.1} s", t.elapsed().as_secs_f64());
        }
    }
}
#[test]
fn a_file_that_is_too_large_is_not_read() {
    let dir = std::env::temp_dir().join(format!("pounce-large-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("large.pounce");
    // holes take no room on disk
    std::fs::File::create(&path).unwrap().set_len(20 << 30).unwrap();
    let t = Instant::now();
    let e = format!("{:#}", load_project(&path).unwrap_err());
    assert!(e.contains("20480 MB, a project at most 512") && t.elapsed().as_secs() < 2, "{e}");
    let many = format!("{{\"format\":\"pounce\",\"x\":[{}1]}}", "{},".repeat(4_000_001));
    assert!(project_from_str(&many, None).unwrap_err().to_string().contains("objects"));
    assert!(without("file.size", || project_from_str(&many, None)).is_ok());
    std::fs::remove_dir_all(dir).unwrap();
}
/// The document says what is in the table.
#[test]
fn the_rules_are_documented() {
    let doc = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/PROJECT_FORMAT.md")).unwrap();
    for (rule, outcome, what) in RULES {
        let row = doc.lines().find(|l| ["repaired", "refused", "kept"].iter().any(|w| l.starts_with(&format!("| `{rule}` | {w} |")))).unwrap_or_else(|| panic!("{rule} is not in docs/PROJECT_FORMAT.md"));
        let word = match outcome { Outcome::Refused => "refused", Outcome::Repaired => "repaired", Outcome::Kept => "kept" };
        assert!(row.contains(word) && row.contains(what), "{rule}: {row}");
    }
}
#[test]
fn putting_right_twice_changes_nothing() {
    let x = Full::new();
    for (rule, outcome, _) in RULES.iter().filter(|r| r.1 == Outcome::Repaired) {
        let _ = outcome;
        for (_, _, change, _) in cases().iter().filter(|c| c.0 == *rule) {
            let mut v = x.v.clone();
            change(&mut v, &x);
            let mut p = open(&v).unwrap();
            assert_eq!(settle(&mut p, true).unwrap(), Vec::<String>::new(), "{rule}");
        }
    }
    assert!(x.cams != x.inner);
}
/// I-5, I-9: what opening would repair or refuse, no edit can store: for every rule the same damage, made by an edit (any command, gesture,
/// import or paste goes through it), is refused. Some rules are about the text of a file alone.
#[test]
fn no_edit_stores_what_opening_would_repair() {
    let x = Full::new();
    const TEXT_ONLY: &[&str] = &["file.size", "file.field", "file.twice", "file.number", "file.missing", "file.lost", "timeline.lost", "param.form"];
    // a link that joins nobody is cleared by the commands that leave one (`unlink_widows`, the edits themselves), one open timeline is chosen
    // (`something_open`); the identity is the session's own; keyframes are in order as soon as they are read or added
    let seen_to = |rule: &str, say: &str| ["project.active", "project.uuid"].contains(&rule) || rule == "param.keys" && !say.contains("impossible") || say == "its linked clip is not there";
    let cases = cases();
    let mut missing = vec![];
    for (rule, outcome, _) in RULES.iter().filter(|r| !TEXT_ONLY.contains(&r.0)) {
        for (_, say, change, _) in cases.iter().filter(|c| c.0 == *rule && !seen_to(rule, c.1)) {
            let mut v = x.v.clone();
            change(&mut v, &x);
            // what stands in the file, before anything is put right
            let bad = look_closer(&v.to_string()).unwrap();
            let d = Document::new(x.p.clone());
            let r = d.edit("damage", "", |p| { *p = bad.clone(); Ok(()) });
            d.gesture_begin("damage");
            let g = d.gesture(|p| { *p = bad.clone(); Ok(()) });
            d.gesture_cancel();
            match (r, g) {
                (Err(e), Err(_)) => {
                    // a range has one place: without the rule the edit is taken, here as at the opening
                    if e.to_string().starts_with("out of range") {
                        let d = Document::new(x.p.clone());
                        if without(rule, || d.edit("damage", "", |p| { *p = bad.clone(); Ok(()) })).is_err() { missing.push(format!("{rule} '{say}': the range stands somewhere else too")) }
                    }
                }
                _ => missing.push(format!("{rule} '{say}' {outcome:?}")),
            }
        }
    }
    assert!(missing.is_empty(), "stored:\n{}", missing.join("\n"));
}
/// What is in memory from before (a step of an earlier version) does not stand in the way of other edits, and cannot get worse.
#[test]
fn what_was_there_before_is_not_held_against_an_edit() {
    let x = Full::new();
    let mut p = x.p.clone();
    p.media_mut(x.m).unwrap().exposure = 500.0;
    p.clip_mut(x.s, x.a).unwrap().name = "n".repeat(5000);
    let d = Document::new(p);
    d.edit("rename", "", |p| { p.media_mut(x.m)?.name = "other".into(); Ok(()) }).unwrap();
    d.edit("opacity", "", |p| { p.clip_mut(x.s, x.a)?.video.set_f(schemas::clip_video(), "opacity", 40.0) }).unwrap();
    let e = d.edit("exposure", "", |p| { p.media_mut(x.m)?.exposure = 600.0; Ok(()) }).unwrap_err().to_string();
    assert!(e.contains("media 1 'other': exposure is 600, possible are -100 to 100; nothing was changed"), "{e}");
    d.edit("exposure", "", |p| { p.media_mut(x.m)?.exposure = 2.0; Ok(()) }).unwrap();
    assert!(d.snapshot().media[&x.m].exposure == 2.0);
}
