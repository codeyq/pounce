//! Invariants, repair of damaged files, file round trips.
mod common;
#[path = "common/every_field.rs"]
mod every_field;
use common::*;
use every_field::rich;
use pn_base::*;
use pn_model::edit::*;
use pn_model::serialize::*;
use pn_model::load::settle;
use pn_model::validate::*;
use pn_model::*;
use std::sync::Arc;

fn f(n: i64) -> Time { R24.from_frame(n) }
/// What `rich` does not have.
const ABSENT: [&str; 0] = [];
/// `offline` is a fact about this machine, not about the project.
fn online(mut p: Project) -> Project { p.media.values_mut().for_each(|m| Arc::make_mut(m).offline = false); p }
fn reload(p: &Project) -> Project { online(project_from_str(&project_bytes(p, None).unwrap(), None).unwrap()) }
#[test]
fn files_are_lossless_and_byte_identical() {
    let (p, _) = rich();
    let q = reload(&p);
    assert!(q == p);
    assert_eq!(project_bytes(&p, None).unwrap(), project_bytes(&q, None).unwrap());
    let mut r = p.clone();
    repair(&mut r);
    assert!(r == p, "repair leaves a sound project alone");
}
/// A field that is not in `rich` is not in the tests that use it: damage, round trips, ids.
#[test]
fn rich_has_every_field() {
    let (p, _) = rich();
    let text = project_bytes(&p, Some(std::path::Path::new("/m"))).unwrap();
    let missing: Vec<&str> = pn_model::foreign::field_names().into_iter().filter(|n| !text.contains(&format!("\"{n}\":"))).collect();
    assert_eq!(missing, ABSENT, "use it in `rich`");
}
/// The fields of a type as its file has them.
fn fields<T: serde::de::DeserializeOwned>() -> Vec<&'static str> {
    use serde::de::{Deserializer, Error, Visitor, value};
    struct Names<'a>(&'a mut Vec<&'static str>);
    impl<'de> Deserializer<'de> for Names<'_> {
        type Error = value::Error;
        fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, value::Error> { Err(value::Error::custom("names only")) }
        fn deserialize_struct<V: Visitor<'de>>(self, _: &'static str, f: &'static [&'static str], _: V) -> Result<V::Value, value::Error> {
            self.0.extend(f);
            Err(value::Error::custom("names only"))
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit unit_struct newtype_struct seq
            tuple tuple_struct map enum identifier ignored_any
        }
    }
    let mut out = vec![];
    let _ = T::deserialize(Names(&mut out));
    out
}
/// Values like this one that are not it: another number, another word, one thing inside of it changed.
fn others(v: &serde_json::Value) -> Vec<serde_json::Value> {
    use serde_json::{Value, json};
    match v {
        Value::Bool(b) => vec![json!(!b)],
        Value::Number(n) => match n.as_i64() {
            Some(i) => vec![json!(i + 1), json!(i + 16), json!(i - 1)],
            None => vec![json!(n.as_f64().unwrap_or(0.0) * 0.5 + 0.1)],
        },
        Value::String(s) => vec![json!(format!("{s}x")), json!("25"), json!("teal")],
        Value::Array(l) => l.iter().take(1).flat_map(others).map(|x| Value::Array([x].into_iter().chain(l[1..].iter().cloned()).collect())).collect(),
        // the names of things first: an id that is another one is another thing
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().filter(|k| *k != "id").collect();
            keys.sort_by_key(|k| (*k != "name", !m[*k].is_number()));
            let with = |k: &String, x: Value| Value::Object(m.iter().map(|(n, y)| (n.clone(), if n == k { x.clone() } else { y.clone() })).collect());
            keys.into_iter().take(3).flat_map(|k| others(&m[k]).into_iter().take(2).map(move |x| with(k, x))).collect()
        }
        Value::Null => vec![],
    }
}
/// What is not looked at when it changes alone, and why nothing that opening would repair can come in by it.
const NOT_JUDGED: &[(&str, &str, &str)] = &[
    ("timeline", "others", "what another program keeps there: any JSON, which nothing here reads"),
    ("track", "others", "the same"),
    ("clip", "others", "the same"),
    ("timeline", "rel", "noted by edits at their end, kept otherwise in memory (`went`), and never refused: what cannot be read is none"),
    ("project", "origins", "noted by the document, not by an edit: who gave which number is no part of what a project is"),
    ("project", "format", "written by the program, not by an edit"),
    ("project", "version", "written by the program, not by an edit"),
    ("project", "minor", "written by the program, not by an edit"),
    ("project", "uuid", "the session's own (`stamp_edit`)"),
    ("project", "next_id", "`id.room` looks at it at every edit"),
    ("project", "active_sequence", "`something_open` chooses one; `validate` refuses what is not there"),
    ("project", "default_chosen", "no rule: every value of its type is one that a file may hold"),
    ("project", "vars", "no rule: every value of its type is one that a file may hold"),
    ("project", "raw", "no rule: every value of its type is one that a file may hold"),
    ("project", "burn", "no rule: every value of its type is one that a file may hold"),
    ("project", "folders", "no rule: every value of its type is one that a file may hold"),
    ("project", "snapshots", "no rule: every value of its type is one that a file may hold"),
    ("project", "handoffs", "no rule: every value of its type is one that a file may hold"),
    ("project", "story", "no rule: every value of its type is one that a file may hold"),
    ("project", "ui", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "id", "filed under its key; `validate` refuses what is not there"),
    ("timeline", "bin", "`validate` refuses what is not there"),
    ("timeline", "drop_frame", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "auto", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "multicam", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "angle_sound", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "sound_angle", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "decompose", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "off", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "album", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "sphere", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "stereo", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "vr180", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "master_muted", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "main_format", "a format that a main output cannot have is stereo: `ChannelFormat::pairs`"),
    ("timeline", "automation_follows", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "script", "no rule: every value of its type is one that a file may hold"),
    ("track", "kind", "tracks stay in their list; `validate` refuses what is not there"),
    ("track", "folder", "a folder that is not there: `validate` refuses it"),
    ("track", "label", "no rule: every value of its type is one that a file may hold"),
    ("track", "locked", "no rule: every value of its type is one that a file may hold"),
    ("track", "muted", "no rule: every value of its type is one that a file may hold"),
    ("track", "solo", "no rule: every value of its type is one that a file may hold"),
    ("track", "sync_lock", "no rule: every value of its type is one that a file may hold"),
    ("track", "target", "no rule: every value of its type is one that a file may hold"),
    ("clip", "off_with", "no rule: every value of its type is one that a file may hold"),
    ("track", "position_lock", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "markers_stay", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "came", "no rule: names that are shown"),
    ("timeline", "dolby", "no rule: a document that is only handed on, as it is"),
    ("timeline", "gapless", "no rule: a timeline with gaps on V1 is made gapless at its next edit, and switching it in is refused while V1 has any"),
    ("clip", "connected", "no rule: a connection to a clip that is not there, or not on V1, is made anew where the clip lies at the next edit"),
    ("timeline", "position_lock", "no rule: every value of its type is one that a file may hold"),
    ("track", "auto_select", "no rule: every value of its type is one that a file may hold"),
    ("track", "source", "no rule: every value of its type is one that a file may hold"),
    ("clip", "link", "`validate` refuses what is not there (and links of one timeline)"),
    ("clip", "media", "`validate` refuses what is not there"),
    ("clip", "group", "`validate` refuses what is not there"),
    ("clip", "sequence", "`validate` refuses what is not there; how deep timelines lie in each other is counted when one of these changes"),
    ("clip", "comp", "`validate` refuses what is not there; how deep timelines lie in each other is counted when one of these changes"),
    ("clip", "fade_in_part", "its place: `placed` looks at it at every edit that changes a clip"),
    ("clip", "fade_out_part", "its place: `placed` looks at it at every edit that changes a clip"),
    ("clip", "life", "its place: `placed` looks at it at every edit that changes a clip"),
    ("clip", "stream", "no rule: every value of its type is one that a file may hold"),
    ("clip", "angle_grade", "no rule: every value of its type is one that a file may hold"),
    ("clip", "conform_lock", "no rule: every value of its type is one that a file may hold"),
    ("clip", "by_ai", "no rule: every value of its type is one that a file may hold"),
    ("track", "by_ai", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "by_ai", "no rule: every value of its type is one that a file may hold"),
    ("project", "by_ai", "no rule: every value of its type is one that a file may hold"),
    ("marker", "comment", "no rule: a comment that is gone leaves its marker as it is"),
    ("clip", "grade_off", "no rule: every value of its type is one that a file may hold"),
    ("clip", "by_frame", "no rule: every value of its type is one that a file may hold"),
    ("clip", "way", "no rule: a way that this version does not know names a mask that is made when it is asked for"),
    ("clip", "enabled", "no rule: every value of its type is one that a file may hold"),
    ("clip", "label", "no rule: every value of its type is one that a file may hold"),
    ("clip", "flags", "no rule: every value of its type is one that a file may hold"),
    ("clip", "reverse", "no rule: every value of its type is one that a file may hold"),
    ("clip", "freeze", "no rule: every value of its type is one that a file may hold"),
    ("clip", "preserve_pitch", "no rule: every value of its type is one that a file may hold"),
    ("clip", "retime", "no rule: every value of its type is one that a file may hold"),
    ("clip", "flow", "no rule: every value of its type is one that a file may hold"),
    ("clip", "channel_mode", "no rule: every value of its type is one that a file may hold"),
    ("clip", "channel_order", "no rule: a place may name any channel; one that the source does not have is silent"),
    ("clip", "role", "no rule: every value of its type is one that a file may hold"),
    ("project", "targets", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "target", "no rule: a name that no target has is none"),
    ("clip", "keys_go", "no rule: every value of its type is one that a file may hold"),
    ("clip", "keys_from", "what is impossible is repaired and told (keys_go.rs); every length that it can be is one that a file may hold"),
    ("clip", "data", "no rule: every value of its type is one that a file may hold"),
    ("clip", "words", "no rule: every value of its type is one that a file may hold"),
    ("clip", "burn", "no rule: every value of its type is one that a file may hold"),
    ("clip", "looked", "no rule: what is said of pictures that were looked at; what it does not say is looked at again"),
];
/// `load/judge.rs` names by hand what it compares: a field that is missing there is stored unseen. Every field of a clip, a track, a timeline and
/// the project is changed alone (to its default, or in its first element); an edit that does only this is looked at, or the field stands in
/// `NOT_JUDGED`.
#[test]
fn every_field_that_an_edit_changes_is_judged() {
    use serde_json::Value;
    let (p, _) = rich();
    let v: Value = serde_json::from_str(&project_bytes(&p, None).unwrap()).unwrap();
    let read = |v: &Value| serde_json::from_value::<Project>(v.clone()).unwrap();
    let b = read(&v);
    let count = |a: &Project| {
        let n = load::looked();
        let _ = load::beyond(&b, a);
        load::looked() - n
    };
    let still = count(&read(&v));
    let mut places: Vec<(&str, String)> = vec![("project", String::new())];
    for (k, s) in v["sequences"].as_object().unwrap() {
        places.push(("timeline", format!("/sequences/{k}")));
        for l in ["video", "audio", "subs"] {
            for (i, t) in s[l].as_array().into_iter().flatten().enumerate() {
                places.push(("track", format!("/sequences/{k}/{l}/{i}")));
                places.extend((0..t["clips"].as_array().map_or(0, Vec::len)).map(|c| ("clip", format!("/sequences/{k}/{l}/{i}/clips/{c}"))));
            }
        }
    }
    let all = [("project", fields::<Project>()), ("timeline", fields::<Sequence>()), ("track", fields::<Track>()), ("clip", fields::<Clip>())];
    let (mut bad, mut judged): (Vec<String>, usize) = (vec![], 0);
    for (kind, names) in &all {
        assert!(names.len() > 10, "{kind}: {names:?}");
        for f in names {
            let not = NOT_JUDGED.iter().find(|n| (n.0, n.1) == (*kind, *f));
            let at: Vec<&String> = places.iter().filter(|p| p.0 == *kind && v.pointer(&p.1).is_some_and(|o| o.get(*f).is_some())).map(|p| &p.1).collect();
            if at.is_empty() && not.is_none() {
                bad.push(format!("{kind}.{f}: `rich` has none"));
                continue;
            }
            // one place where it counts is enough: some have a field only beside another one
            let (mut other, mut seen) = (false, false);
            for at in at {
                for x in others(&v.pointer(at).unwrap()[*f]).into_iter().map(Some).chain([None]) {
                    let mut w = v.clone();
                    let o = w.pointer_mut(at).unwrap().as_object_mut().unwrap();
                    match x {
                        Some(x) => drop(o.insert(f.to_string(), x)),
                        None => drop(o.remove(*f)),
                    }
                    let Ok(a) = serde_json::from_value::<Project>(w) else { continue };
                    other |= a != b;
                    seen |= a != b && count(&a) != still;
                }
            }
            if !other && not.is_none() {
                bad.push(format!("{kind}.{f}: nothing that was tried makes it another one"));
                continue;
            }
            match (seen, not) {
                (true, None) => judged += 1,
                (false, Some(_)) => {}
                (true, Some(n)) => bad.push(format!("{kind}.{f}: is looked at, and stands in NOT_JUDGED: {}", n.2)),
                (false, None) => bad.push(format!("{kind}.{f}: changes unseen")),
            }
        }
    }
    println!("{judged} fields are judged, {} are not", NOT_JUDGED.len());
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Every id of a project moves when it is taken into another one: a forgotten one would name something else there.
#[test]
fn every_id_moves() {
    let (mut p, _) = rich();
    p.snapshots.clear();
    let fresh = p.up_to_date().len();
    merge::shift_ids(&mut p, 1_000_000_000);
    assert_eq!(validate(&p), Vec::<String>::new());
    assert_eq!((fresh, p.up_to_date().len()), (1, 1), "a variant follows its master under other ids");
    let text = project_bytes(&p, None).unwrap();
    let left: Vec<&str> = text.lines().filter(|l| l.split(|c: char| !c.is_ascii_digit()).any(|n| n.len() == 7 && n.starts_with("7000"))).collect();
    assert!(left.is_empty(), "{left:?}");
}
#[test]
fn every_animated_value_survives() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 0, 100);
    let s = g.s;
    let c = g.p.clip_mut(s, v).unwrap();
    for d in schemas::clip_video().defs {
        let whole = |x: f32| if d.ty.discrete() { x.ceil() } else { x };
        let k = |n: i64, x: f32| Keyframe { t: f(n), v: [whole(x), 0.7, 0.1, 9.0], interp: if n == 0 { Interp::Linear } else { Interp::Bezier }, ease: [0.1, 0.2, 0.3, 0.4], off: n == 5, h: [[0.0; 4]; 2], gathered: false };
        c.video.add_key(schemas::clip_video(), d.id, k(0, 0.25)).unwrap();
        c.video.add_key(schemas::clip_video(), d.id, k(5, 0.1)).unwrap();
        c.video.set_keys(schemas::clip_video(), d.id, vec![k(7, 0.3), k(3, 1.0 / 3.0)]).unwrap();
    }
    c.gen_params.set_text("text", "x");
    assert!(reload(&g.p) == g.p);
    let c = g.p.clip_mut(s, v).unwrap();
    for d in schemas::clip_video().defs { c.video.clear_keys(schemas::clip_video(), d.id, f(4)) }
    assert!(reload(&g.p) == g.p);
}
#[test]
fn numbers_that_are_not_finite_do_not_cost_the_file() {
    let (mut p, s) = rich();
    // (of another timeline: the one that is open stays as it is)
    let g = p.sequences.values().filter(|x| x.id != s).flat_map(|s| s.tracks()).flat_map(|t| &t.clips).find(|c| c.grade.is_some()).unwrap().id;
    let q = p.sequences.values().find(|x| x.clip(g).is_some()).unwrap().id;
    mutate_grade(&mut p, q, g, |x| { x.nodes[0].pos = [f32::NAN, f32::INFINITY]; Ok(()) }).unwrap();
    p.media.values_mut().for_each(|m| Arc::make_mut(m).exposure = f32::NAN);
    let r = reload(&p);
    assert_eq!(r.sequences[&q].clip(g).unwrap().grade.as_ref().unwrap().nodes[0].pos, [0.0, 0.0]);
    assert!(r.media.values().all(|m| m.exposure == 0.0) && r.ui == p.ui && r.queue == p.queue);
    assert!(validate(&r).is_empty() && r.sequences[&s] == p.sequences[&s]);
}
type Damage = (&'static str, fn(&mut Project, Id));
fn clip_at(p: &mut Project, s: Id, i: usize) -> &mut Clip { let t = Arc::make_mut(&mut p.seq_mut(s).unwrap().video[0]); Arc::make_mut(&mut t.clips[i]) }
fn mixed(p: &mut Project) -> &mut Sequence { let id = *p.sequences.iter().find(|s| !s.1.buses.is_empty()).unwrap().0; p.seq_mut(id).unwrap() }
trait A1 { fn feed_mut_of_a1(&mut self) -> &mut Feed; }
impl A1 for Sequence { fn feed_mut_of_a1(&mut self) -> &mut Feed { &mut Arc::make_mut(&mut self.audio[0]).feed } }
fn some_media(p: &mut Project) -> &mut MediaItem { let id = *p.media.iter().find(|m| !m.1.transcripts.is_empty()).unwrap().0; p.media_mut(id).unwrap() }
fn transcript(p: &mut Project) -> &mut Transcript { Arc::make_mut(&mut some_media(p).transcripts[0]) }
const DAMAGE: &[Damage] = &[
    ("overlap", |p, s| clip_at(p, s, 1).start = Time(0)),
    ("no duration", |p, s| clip_at(p, s, 0).dur = Time(0)),
    ("starts before 0", |p, s| clip_at(p, s, 0).start = Time(-R24.frame_dur().0)),
    ("frame grid", |p, s| clip_at(p, s, 2).start += Time(5)),
    ("bad speed", |p, s| clip_at(p, s, 0).speed = f64::NAN),
    ("negative source", |p, s| clip_at(p, s, 0).src_in = Time(-4)),
    ("out of range", |p, s| clip_at(p, s, 0).key_origin = Time(i64::MIN / 2)),
    ("fades longer", |p, s| clip_at(p, s, 0).fade_in = Time::SECOND * 900),
    ("bad part of a fade", |p, s| clip_at(p, s, 0).fade_in_part = Beyond { before: Time(5), after: Time::ZERO }),
    ("bad part of a fade", |p, s| { let c = clip_at(p, s, 0); (c.fade_out, c.fade_out_part) = (c.dur / 2, Beyond { before: Time::ZERO, after: Time(-5) }) }),
    ("bad part of its life", |p, s| clip_at(p, s, 0).life = Beyond { before: Time::ZERO, after: Time(-5) }),
    ("missing media", |p, s| clip_at(p, s, 0).media = 5_000),
    ("missing timeline", |p, s| { let c = clip_at(p, s, 0); (c.kind, c.sequence) = (ClipKind::Compound, 5_000) }),
    ("bad link", |p, s| clip_at(p, s, 0).link = u64::MAX),
    ("missing grade group", |p, s| clip_at(p, s, 0).group = 77_777),
    ("bad effect id", |p, s| clip_at(p, s, 0).fx = vec![Effect::new(0, "glow"), Effect::new(0, "glow")]),
    ("bad transition", |p, s| clip_at(p, s, 0).head = Some(Transition { align: f32::NAN, ..Default::default() })),
    ("transition longer", |p, s| clip_at(p, s, 0).tail = Some(Transition { dur: Time::SECOND * 900, ..Default::default() })),
    ("unsorted speed ramp", |p, s| clip_at(p, s, 0).remap = vec![RemapPoint { t: Time(5), src: Time(0), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: Time(1), src: Time(0), interp: Interp::Linear, ..Default::default() }]),
    ("is used by", |p, s| { let id = clip_at(p, s, 0).id; clip_at(p, s, 1).id = id }),
    ("is used by", |p, s| { let id = p.seq_mut(s).unwrap().video[0].id; p.seq_mut(s).unwrap().markers[0].id = id }),
    ("not below next_id", |p, _| p.next_id = 2),
    ("node graph has a cycle", |p, s| {
        let g = Grade { nodes: vec![Node { id: 1, inputs: vec![2], ..Default::default() }, Node { id: 2, inputs: vec![1], ..Default::default() }], output: 2, ..Default::default() };
        clip_at(p, s, 0).grade = Some(Arc::new(g));
    }),
    ("missing node", |p, s| clip_at(p, s, 0).grade = Some(Arc::new(Grade { nodes: vec![Node { id: 1, inputs: vec![9], ..Default::default() }], output: 8, ..Default::default() }))),
    ("bad node id", |p, s| clip_at(p, s, 0).grade = Some(Arc::new(Grade { nodes: vec![Node { id: 1, ..Default::default() }, Node { id: 1, ..Default::default() }], output: 1, ..Default::default() }))),
    ("too many inputs", |p, s| clip_at(p, s, 0).grade = Some(Arc::new(Grade { nodes: vec![Node { id: 1, inputs: vec![0, 0], ..Default::default() }], output: 1, ..Default::default() }))),
    ("wrong list", |p, s| { let t = &mut p.seq_mut(s).unwrap().audio[0]; Arc::make_mut(t).kind = TrackKind::Video }),
    ("contains itself", |p, s| { let c = clip_at(p, s, 0); (c.kind, c.sequence) = (ClipKind::Compound, s) }),
    ("active timeline", |p, _| p.active_sequence = 9_999),
    ("bad format", |p, s| p.seq_mut(s).unwrap().rate = FrameRate::new(29733, 1000)),
    ("bad format", |p, s| p.seq_mut(s).unwrap().rate = FrameRate::new(0, 0)),
    ("missing bin", |p, s| p.seq_mut(s).unwrap().bin = 9_999),
    ("no way to the root", |p, _| { let b = p.bins[0].id; p.bins[0].parent = b }),
    ("marker time", |p, s| p.seq_mut(s).unwrap().markers[0].t = Time(-5)),
    ("missing take", |p, _| { let s = mixed(p); let c = Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[0]); c.take = 9 }),
    ("missing bus", |p, _| mixed(p).feed_mut_of_a1().out = 9_999),
    ("bad send id", |p, _| mixed(p).feed_mut_of_a1().sends[0].id = 0),
    ("missing group", |p, _| mixed(p).feed_mut_of_a1().vca = 9_999),
    ("feeds itself", |p, _| { let s = mixed(p); let id = s.buses[1].id; Arc::make_mut(&mut s.buses[1]).feed.out = id }),
    ("is used by", |p, _| { let s = mixed(p); let id = s.buses[0].id; Arc::make_mut(&mut s.buses[1]).id = id }),
    ("bad comment", |p, s| p.seq_mut(s).unwrap().comments[0].t = Time(-5)),
    ("bad comment", |p, s| p.seq_mut(s).unwrap().comments[0].shapes.push(Drawing::default())),
    ("empty range", |p, _| some_media(p).limit = Some([f(9), f(9)])),
    ("overlap", |p, _| transcript(p).words[0].end = f(15)),
    ("transcript of media", |p, _| { let m = some_media(p); m.transcripts[1] = m.transcripts[0].clone() }),
    ("transcript of media", |p, _| transcript(p).words[1].speaker = 4),
    ("spans two timelines", |p, s| {
        let link = clip_at(p, s, 0).link;
        let other = *p.sequences.keys().find(|k| **k != s).unwrap();
        for t in p.seq_mut(other).unwrap().tracks_mut() { for c in &mut Arc::make_mut(t).clips { Arc::make_mut(c).link = link } }
    }),
];
#[test]
fn damage_is_reported_and_repaired() {
    for (what, damage) in DAMAGE {
        let (mut p, s) = rich();
        damage(&mut p, s);
        let errors = validate(&p);
        assert!(errors.iter().any(|e| e.contains(what)), "{what}: {errors:?}");
        let clips = |p: &Project| p.sequences.values().flat_map(|s| s.tracks()).map(|t| t.clips.len()).sum::<usize>();
        let n = clips(&p);
        if p.sequences[&s].rate.num == 0 {
            // which rate it was can only be guessed
            assert!(settle(&mut p, true).unwrap_err().to_string().contains("frame rate"), "{what}");
            continue;
        }
        let mut old = p.clone();
        let notes = settle(&mut p, true).unwrap();
        assert!(!notes.is_empty(), "{what}");
        // what is left of the former repair makes it sound too
        repair(&mut old);
        assert_eq!(validate(&old), Vec::<String>::new(), "{what}");
        assert_eq!(validate(&p), Vec::<String>::new(), "{what}");
        assert_eq!(clips(&p), n, "{what}: no clip is lost");
        // what is repaired can be edited and saved
        assert!(reload(&p) == online(p.clone()), "{what}");
        split(&mut p, s, f(30), &[], true).unwrap();
        assert_eq!(validate(&p), Vec::<String>::new(), "{what}");
    }
    // everything at once
    let (mut p, s) = rich();
    for (_, damage) in DAMAGE.iter().filter(|d| !d.0.contains("format")) { damage(&mut p, s) }
    settle(&mut p, true).unwrap();
    assert_eq!(validate(&p), Vec::<String>::new());
    assert_eq!(settle(&mut p, true).unwrap(), Vec::<String>::new(), "once is enough");
}
#[test]
fn files_that_are_not_projects_are_refused() {
    for bad in ["", "{", "[]", "{}", r#"{"format":"other"}"#, r#"{"format":"pounce","version":99}"#, r#"{"format":"pounce","version":1,"media":7}"#] {
        assert!(project_from_str(bad, None).is_err(), "{bad}");
    }
    let p = project_from_str(r#"{"format":"pounce","version":1}"#, None).unwrap();
    assert!(validate(&p).is_empty());
}
/// Random damage to the JSON text: loading either fails cleanly or gives a sound project.
#[test]
fn damaged_json_never_breaks_anything() {
    let (p, _) = rich();
    let good: serde_json::Value = serde_json::from_str(&project_bytes(&p, None).unwrap()).unwrap();
    let mut x = 0x1234_5678_9abc_def1u64;
    let mut rnd = move |n: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 20) as usize % n.max(1) };
    fn walk<'a>(v: &'a mut serde_json::Value, rnd: &mut dyn FnMut(usize) -> usize) -> &'a mut serde_json::Value {
        let n = match v { serde_json::Value::Object(o) => o.len(), serde_json::Value::Array(a) => a.len(), _ => 0 };
        if n == 0 || rnd(9) == 0 { return v }
        let i = rnd(n);
        match v {
            serde_json::Value::Object(o) => walk(o.values_mut().nth(i).unwrap(), rnd),
            serde_json::Value::Array(a) => walk(&mut a[i], rnd),
            _ => unreachable!(),
        }
    }
    let (mut loaded, mut direct, tries) = (0, 0, if cfg!(debug_assertions) { 600 } else { 4_000 });
    for i in 0..tries {
        let mut v = good.clone();
        for _ in 0..1 + rnd(4) {
            let junk = [serde_json::json!(-1), serde_json::json!(0), serde_json::json!(1), serde_json::json!(u64::MAX), serde_json::json!(i64::MIN), serde_json::json!(i64::MAX), serde_json::json!(1e300), serde_json::json!(null), serde_json::json!([]), serde_json::json!({}), serde_json::json!(""), serde_json::json!(true), serde_json::json!(29400000), serde_json::json!(3)];
            let at = walk(&mut v, &mut rnd);
            match at {
                serde_json::Value::Array(a) if !a.is_empty() && rnd(2) == 0 => { let k = rnd(a.len()); let c = a[k].clone(); if rnd(2) == 0 { a.push(c) } else { a.remove(k); } }
                serde_json::Value::Object(o) if !o.is_empty() && rnd(2) == 0 => { let k = o.keys().nth(rnd(o.len())).unwrap().clone(); o.remove(&k); }
                _ => *at = junk[rnd(junk.len())].clone(),
            }
        }
        let Ok(q) = project_from_str(&v.to_string(), None) else { continue };
        loaded += 1;
        if let Some(p) = pn_model::foreign::open_known(&v.to_string()) {
            direct += 1;
            let mut c = look_closer(&v.to_string()).unwrap();
            assert_eq!(p.foreign.notes, c.foreign.notes, "try {i}: {v}");
            // looked at closely a default that is written out is also remembered
            c.foreign = p.foreign.clone();
            assert!(p == c, "try {i}: read directly and closely\n{v}");
        }
        let errors = validate(&q);
        assert!(errors.is_empty(), "try {i}: {errors:?}\n{v}");
        let (q, mut r) = (online(q.clone()), reload(&q));
        let (a, b) = (project_bytes(&q, None).unwrap(), project_bytes(&r, None).unwrap());
        let at = a.lines().zip(b.lines()).position(|(x, y)| x != y).unwrap_or(0);
        let near = |s: &str| s.lines().skip(at.saturating_sub(12)).take(30).collect::<Vec<_>>().join("\n");
        assert!(a == b, "try {i}:\n{}\n-----\n{}\n{:?}\n{v}", near(&a), near(&b), q.foreign);
        // what was put right is said once
        r.foreign = q.foreign.clone();
        assert!(q == r, "try {i}: equal bytes, different values\n{v}");
    }
    assert!(loaded > tries / 20 && direct > 10, "{loaded} of {tries} loaded, {direct} directly");
}

/// Every field of a project comes back by undo from a state that was put away (core-undo).
#[test]
fn every_field_comes_back_by_undo() {
    let (p, _) = rich();
    let first = p.clone();
    let d = pn_model::Document::new(p);
    d.set_undo_limits(pn_model::UndoLimits { window: 0, packed: 0, block: 1, ..Default::default() });
    for k in 0..3 {
        d.edit("Notes", "", |p| {
            p.notes = format!("{k}");
            Ok(())
        })
        .unwrap();
    }
    let r = d.undo_room();
    assert!(r.window <= 2 && r.files > 0 && r.whole == 0, "{r:?}");
    while d.undo() {}
    assert_eq!(d.position().0, 0);
    let mut back = pn_model::Project::clone(&d.snapshot());
    back.uuid = first.uuid.clone();
    assert!(back == first);
    assert_eq!(pn_model::serialize::project_value(&back).unwrap(), pn_model::serialize::project_value(&first).unwrap());
}
