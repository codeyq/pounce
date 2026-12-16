//! What a film names is found of its texts as `serde_json::to_value` makes them, walked without the tree (`fence::each_text`): every text with the key
//! that it stands under, in the order of the tree.
mod common;
#[path = "common/every_field.rs"]
mod every_field;
use pn_model::fence::{APART, Walked, each_text};
use pn_model::*;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// Every text of the tree with its key, members under a key of `APART` left out.
fn of_tree(key: &str, v: &Value, out: &mut Vec<(String, String)>) {
    match v {
        Value::String(s) => out.push((key.to_string(), s.clone())),
        Value::Array(a) => a.iter().for_each(|x| of_tree(key, x, out)),
        Value::Object(o) => o.iter().filter(|(k, _)| !APART.contains(&k.as_str())).for_each(|(k, x)| of_tree(k, x, out)),
        _ => {}
    }
}
fn walked<T: Serialize>(v: &T) -> Result<Vec<(String, String)>, Walked> {
    let mut out = vec![];
    each_text(v, &mut |k, s| out.push((k.to_string(), s.to_string())))?;
    Ok(out)
}
fn tree<T: Serialize>(v: &T) -> Vec<(String, String)> {
    let mut out = vec![];
    of_tree("", &serde_json::to_value(v).unwrap(), &mut out);
    out
}
#[derive(Serialize)]
enum Kind {
    Plain,
    One(String),
    Two(String, u8),
    Named { path: String, snapshots: Vec<String> },
    #[serde(rename = "meta")]
    Meta(String),
}
#[derive(Serialize)]
struct Unit;
#[derive(Serialize)]
struct Wrapped(String);
#[derive(Serialize)]
struct Every {
    path: String,
    name: &'static str,
    maybe: Option<String>,
    none: Option<String>,
    list: Vec<String>,
    lists: Vec<Vec<String>>,
    by_name: BTreeMap<String, String>,
    by_number: BTreeMap<u64, Vec<String>>,
    by_flag: HashMap<bool, String>,
    kinds: Vec<Kind>,
    unit: Unit,
    wrapped: Wrapped,
    pair: (String, i32, char),
    letter: char,
    big: i128,
    bytes: Vec<u8>,
    snapshots: Vec<String>,
    meta: BTreeMap<String, String>,
    value: Value,
    float: f64,
}
/// A value with every form that serde has, and texts under keys that are kept apart, inside lists and variants.
#[test]
fn every_form_is_walked_as_the_tree_has_it() {
    let s = |x: &str| x.to_string();
    let v = Every {
        path: s("/Volumes/A/one.mov"),
        name: "~/a name",
        maybe: Some(s("./here")),
        none: None,
        list: vec![s("/a"), s("b"), s("file:///c")],
        lists: vec![vec![s("/x/y")], vec![], vec![s("../z")]],
        by_name: [(s("lut"), s("/l.cube")), (s("text"), s("/words")), (s("ui"), s("/apart"))].into(),
        by_number: [(7, vec![s("/seven")]), (12, vec![])].into(),
        by_flag: [(true, s("/yes"))].into(),
        kinds: vec![Kind::Plain, Kind::One(s("/one")), Kind::Two(s("/two"), 2), Kind::Named { path: s("/named"), snapshots: vec![s("/no")] }, Kind::Meta(s("/apart too"))],
        unit: Unit,
        wrapped: Wrapped(s("/wrapped")),
        pair: (s("/pair"), -3, 'é'),
        letter: '/',
        big: -12,
        bytes: vec![1, 2, 3],
        snapshots: vec![s("/kept apart")],
        meta: [(s("k"), s("/apart"))].into(),
        value: serde_json::json!({"path": "/in a value", "list": ["/v", 2, {"vars": "/apart", "x": "/deep"}]}),
        float: f64::NAN,
    };
    let w = walked(&v).unwrap();
    assert_eq!(w, tree(&v));
    assert!(w.iter().any(|x| x == &(s("path"), s("/named"))) && !w.iter().any(|x| x.1.contains("apart")), "{w:?}");
}
/// The project that has every part of the model, and a film of many media and timelines.
#[test]
fn a_project_is_walked_as_the_tree_has_it() {
    let (p, _) = every_field::rich();
    let w = walked(&p).unwrap();
    assert!(w.len() > 50, "{}", w.len());
    assert_eq!(w, tree(&p));
    let mut f = Project::default();
    let r = pn_base::FrameRate::new(25, 1);
    for i in 0..300 {
        let m = f.add_media(MediaItem { name: format!("C{i:04}.MP4"), path: format!("/no/such/disk/C{i:04}.MP4"), offline: true, ..Default::default() });
        if i % 30 == 0 {
            let c = Clip { media: m, name: format!("shot {i}"), dur: r.from_frame(50), ..Default::default() };
            let t = std::sync::Arc::new(Track { kind: TrackKind::Video, clips: vec![std::sync::Arc::new(c)], ..Default::default() });
            f.add_sequence(Sequence { name: format!("Reel {i}"), rate: r, video: vec![t], ..Default::default() });
        }
    }
    assert_eq!(walked(&f).unwrap(), tree(&f));
}
/// Where the tree would keep one of two members of one name, or cannot be made, the walk says so.
#[test]
fn what_the_tree_cannot_hold_is_said() {
    struct Twice;
    impl Serialize for Twice {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            use serde::ser::SerializeMap;
            let mut m = s.serialize_map(None)?;
            m.serialize_entry("path", "/a")?;
            m.serialize_entry("path", "/b")?;
            m.end()
        }
    }
    assert!(matches!(walked(&Twice), Err(Walked::Twice)));
    let odd: BTreeMap<(u8, u8), String> = [((1, 2), "/x".to_string())].into();
    assert!(serde_json::to_value(&odd).is_err() && matches!(walked(&odd), Err(Walked::Not(_))));
    assert!(serde_json::to_value(&[i128::MAX]).is_err() && matches!(walked(&[i128::MAX]), Err(Walked::Not(_))));
}
