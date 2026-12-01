//! Colour spaces of one's own in a project: every place where a name of one can stand gets its mark, and the definition is carried as long as it stands
//! anywhere. The places are looked for in the text of the project, not by the list that the model has of them.
use pn_model::own_spaces::{self, Beside, Known, OwnSpace};
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn known() {
    own_spaces::connect(Known {
        any: || true,
        marked: |id| {
            let p = own_spaces::plain(id);
            p.starts_with("x-").then(|| format!("{p}@0123456789ab"))
        },
        definition: |id| Some(json!({"id": own_spaces::plain(id)})),
        take: |_| Beside::Same,
    });
}
/// Texts of a project that name one of these, with the way to them.
fn named(v: &Value, way: &str, out: &mut Vec<(String, String)>) {
    match v {
        Value::String(s) if s.starts_with("x-") || s.starts_with("[\"x-") => out.push((way.into(), s.clone())),
        Value::Array(l) => l.iter().enumerate().for_each(|(i, x)| named(x, &format!("{way}/{i}"), out)),
        Value::Object(m) => m.iter().for_each(|(k, x)| named(x, &format!("{way}/{k}"), out)),
        _ => {}
    }
}
fn places(p: &Project) -> Vec<(String, String)> {
    let mut v = serde_json::to_value(p).unwrap();
    v.as_object_mut().unwrap().remove("spaces");
    let mut out = vec![];
    named(&v, "", &mut out);
    out
}
/// A project that names one in every place that there is, each with a name of its own.
fn everywhere() -> (Project, usize) {
    let mut n = 0;
    let mut name = || {
        n += 1;
        format!("x-{n}")
    };
    let mut p = Project { next_id: 1000, ..Default::default() };
    let pipeline = |n: &mut dyn FnMut() -> String| ColorPipeline { lut_input: n(), lut_output: n(), ..Default::default() };
    let params = |n: &mut dyn FnMut() -> String| {
        let mut s = ParamSet::default();
        s.set_text("in_space", &n());
        s.set_text("out_space", &n());
        s
    };
    let grade = |n: &mut dyn FnMut() -> String, id: Id| Arc::new(Grade { pipeline: pipeline(n), nodes: vec![Node { id, params: params(n), ..Default::default() }], ..Default::default() });
    let clip = |n: &mut dyn FnMut() -> String, id: Id| {
        let mut e = Effect::new(id + 1, "color_space_transform");
        e.params = params(n);
        Arc::new(Clip { id, grade: Some(grade(n, id + 2)), versions: vec![grade(n, id + 3)], fx: vec![e], ..Default::default() })
    };
    (p.color.working, p.color.output) = (name(), name());
    p.color.defaults = pipeline(&mut name);
    p.camera_rules.push(CameraRule { matches: name(), pipeline: pipeline(&mut name) });
    let info = MediaInfo { color_space: name(), ..Default::default() };
    p.media.insert(7, Arc::new(MediaItem { id: 7, color_space_override: name(), info, pipeline: pipeline(&mut name), grades: vec![grade(&mut name, 20)], original: Some(clip(&mut name, 30)), ..Default::default() }));
    let track = |n: &mut dyn FnMut() -> String, id: Id| Arc::new(Track { id, clips: vec![clip(n, id + 1)], ..Default::default() });
    let seq = Sequence { output: name(), grade: Some(grade(&mut name, 40)), video: vec![track(&mut name, 50)], subs: vec![track(&mut name, 60)], ..Default::default() };
    p.add_sequence(seq);
    let node = |n: &mut dyn FnMut() -> String, id: Id, inner: Option<Arc<Comp>>| CompNode { id, params: params(n), inner, ..Default::default() };
    let inside = Arc::new(Comp { nodes: vec![node(&mut name, 80, None)], ..Default::default() });
    p.comps.insert(70, Arc::new(Comp { id: 70, nodes: vec![node(&mut name, 71, Some(inside))], ..Default::default() }));
    let version = GroupVersion { name: "b".into(), pre: Some(grade(&mut name, 90)), post: Some(grade(&mut name, 91)) };
    p.groups.push(Arc::new(GradeGroup { id: 92, pre: Some(grade(&mut name, 93)), post: Some(grade(&mut name, 94)), versions: vec![version], ..Default::default() }).as_ref().clone());
    p.stills.push(Still { id: 95, grade: grade(&mut name, 96), ..Default::default() });
    let mut job = RenderJob { id: 97, ..Default::default() };
    job.params.set_text("color_space", &name());
    p.queue.push(job);
    p.draft.params.set_text("color_space", &name());
    let made = [("98".to_string(), clip(&mut name, 99))].into();
    Arc::make_mut(&mut p.story).variants.insert(98, Variant { made, ..Default::default() });
    (p, n)
}
#[test]
fn every_name_has_its_mark_and_its_definition() {
    known();
    let (mut p, n) = everywhere();
    let before = places(&p);
    let names: std::collections::BTreeSet<&String> = before.iter().map(|x| &x.1).collect();
    assert_eq!((before.len(), names.len()), (n, n), "each of its own: {before:#?}");
    assert!(n > 60, "{n}");
    own_spaces::settle(&mut p);
    let after = places(&p);
    for (a, b) in before.iter().zip(&after) {
        assert_eq!((&b.0, &b.1), (&a.0, &format!("{}@0123456789ab", a.1)));
    }
    let mut carried: Vec<&str> = p.spaces.iter().map(|s| own_spaces::plain(&s.id)).collect();
    carried.sort();
    assert_eq!(carried, names.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    assert!(p.spaces.iter().all(|s| s.def["id"] == own_spaces::plain(&s.id)));
    // what is settled stays as it is, and nothing is copied for it
    let q = p.clone();
    own_spaces::settle(&mut p);
    assert!(p == q && p.media[&7].as_ref() as *const _ == q.media[&7].as_ref() as *const _);
    // one after the other goes: what nothing names any more is not carried
    for (way, name) in &after {
        let mut v = serde_json::to_value(&q).unwrap();
        let x = way.split('/').skip(1).fold(&mut v, |v, k| match v {
            Value::Array(l) => &mut l[k.parse::<usize>().unwrap()],
            v => &mut v[k],
        });
        *x = json!("rec709");
        let mut r: Project = serde_json::from_value(v).unwrap();
        own_spaces::settle(&mut r);
        assert!(r.spaces.len() == n - 1 && r.spaces.iter().all(|s| s.id != *name), "{way}");
    }
    // a project that has one of the name means its own
    let mut r = q.clone();
    r.spaces.iter_mut().for_each(|s| s.id = format!("{}@ffffffffffff", own_spaces::plain(&s.id)));
    r.color.working = "x-1".into();
    own_spaces::settle(&mut r);
    assert_eq!(r.color.working, "x-1@ffffffffffff");
    // words that mean something else, and spaces that Pounce has, are left alone
    for w in ["auto", "native", "rec709", "model:x-1", ""] {
        let mut r = Project::default();
        r.color.working = w.into();
        own_spaces::settle(&mut r);
        assert!(r.color.working == w && r.spaces.is_empty(), "{w}");
    }
    let _ = OwnSpace::default();
}
