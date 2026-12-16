//! Several photos are named that are in no set: what is asked for is done to each of them, in one step. What is said as "so much more" is more than each has; what one of
//! them cannot have is no reason to leave the others as they are. And which of their masks are the same.
mod cutting;
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use cutting::*;
use people::{Person, Place, portrait};
use pn_commands::tools::photo_parts as parts;
use pn_media::{Image, ImageFormat};
use serde_json::{Value, json};
use std::path::Path;

type Id = pn_base::Id;
const W: u32 = 1200;
const H: u32 = 800;
const HEAD: f32 = 0.085;
const CHEST: f32 = 0.3 + HEAD * 2.8;
struct Desk {
    f: Film,
    clips: Vec<String>,
}
/// Photos that are in no set, with people in them: who, and where their head is.
fn desk(name: &str, photos: &[&[(usize, f32)]]) -> Desk {
    let f = picture_film(&format!("several-{name}"), 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
    let ids: Vec<Value> = photos
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let all: Vec<Place> = v.iter().map(|(who, x)| Place { who: Person::cast(*who), head: [*x, 0.3], size: HEAD }).collect();
            let px = match all.is_empty() {
                true => (0..W * H).map(|_| [0.35 + 0.1 * i as f32, 0.4, 0.45, 1.0]).collect(),
                false => portrait(W, H, &all, 1.0).bgra.as_chunks::<4>().0.iter().map(|c| [c[2], c[1], c[0], 255].map(|v| v as f32 / 255.0)).collect(),
            };
            let p = f.dir.join(format!("photo_{i}.png"));
            pn_media::save_image(&p, &Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png8, 1.0).unwrap();
            f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone()
        })
        .collect();
    let o = f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
    let clips = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
    Desk { f, clips }
}
impl Desk {
    fn photo(&self, v: Value) -> Value {
        self.f.call("photo", v)
    }
    fn edit(&self, ids: &[String], values: Value) -> Value {
        self.photo(json!({"op": "edit", "ids": ids, "values": values}))
    }
    fn out(&self) -> Vec<Image> {
        let o = self.photo(json!({"op": "export", "album": "A", "folder": self.f.dir.join("out"), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true}));
        o["photos"].as_array().unwrap().iter().map(|p| pn_media::load_image(Path::new(p["path"].as_str().unwrap())).unwrap()).collect()
    }
    fn clip(&self, i: usize) -> std::sync::Arc<pn_model::Clip> {
        let p = self.f.app.engine.doc.snapshot();
        let id: Id = self.clips[i][5..].parse().unwrap();
        p.sequences.values().find_map(|q| q.clip(id)).unwrap().clone()
    }
    fn node(&self, i: usize, k: &str) -> f64 {
        self.clip(i).grade.as_ref().map_or(0.0, |g| pn_commands::tools::photo_values::now(&g.nodes[0], k).unwrap())
    }
    /// Masks of a photo: owner and node.
    fn masks(&self, i: usize) -> Vec<(Id, Id)> {
        let c = self.clip(i);
        c.grade.iter().flat_map(|g| &g.nodes).filter(|n| parts::is_mask(n)).map(|n| (c.id, n.id)).collect()
    }
    fn same(&self, (owner, node): (Id, Id), i: usize) -> Option<Id> {
        parts::same_in(&self.f.app.engine.doc.snapshot(), owner, node, self.clips[i][5..].parse().unwrap())
    }
}
fn moved(a: &Image, b: &Image, x: f32, y: f32) -> f32 {
    let at = |i: &Image| i.px[((y * i.h as f32) as u32 * i.w + (x * i.w as f32) as u32) as usize];
    let (p, q) = (at(a), at(b));
    (0..3).map(|k| (p[k] - q[k]).abs()).fold(0.0, f32::max)
}
/// So much more is more than each has, and no more than it can have.
#[test]
fn so_much_more_of_each() {
    let d = desk("more", &[&[], &[], &[]]);
    for (i, c) in d.clips.iter().enumerate() {
        let v = i as f64;
        d.edit(std::slice::from_ref(c), json!({"clarity": 10.0 + 40.0 * v, "exposure": 0.5 * v, "contrast": -10.0 + 5.0 * v, "red_hue": 20.0 * v, "straighten": v, "look": "clean_cinema", "look_amount": 50.0 + 60.0 * v}));
    }
    let add = |x: f64| json!({"add": x});
    let steps = d.f.app.engine.doc.position().0;
    d.edit(&d.clips, json!({"clarity": add(15.0), "exposure": add(-0.25), "contrast": add(1.5), "red_hue": add(-5.0), "straighten": add(2.0), "look_amount": add(40.0), "grading_balance": add(30.0)}));
    assert_eq!(d.f.app.engine.doc.position().0, steps + 1, "one step");
    for i in 0..3 {
        let v = i as f64;
        let c = d.clip(i);
        let sc = pn_model::schemas::clip_video();
        let near = |a: f64, b: f64, what: &str| assert!((a - b).abs() < 1e-3, "photo {i}: {what} {a} {b}");
        near(pn_commands::tools::photo_effects::value(&c.fx, "clarity") as f64, (25.0 + 40.0 * v).min(100.0), "clarity");
        near(d.node(i, "exposure"), 0.5 * v - 0.25, "exposure");
        near(d.node(i, "contrast"), -8.5 + 5.0 * v, "contrast");
        near(d.node(i, "red_hue"), 20.0 * v - 5.0, "red hue");
        near(d.node(i, "grading_balance"), 30.0, "balance");
        near(c.video.f(sc, pn_model::schemas::cv::ROTATION, pn_base::Time::ZERO) as f64, v + 2.0, "straighten");
        near(pn_commands::tools::photo_looks::now(&c).1 as f64 * 100.0, (90.0 + 60.0 * v).min(200.0), "look");
    }
    let no = |v: Value| d.f.no("photo", json!({"op": "edit", "ids": d.clips, "values": v}));
    assert!(no(json!({"clarity": {"add": "much"}})).contains("5 more than each photo has"));
}
/// What one of them has not is left out of it: how something is sharpened that is not, the amount of a look that is not there.
#[test]
fn what_one_has_not_is_no_matter_to_the_others() {
    let d = desk("not", &[&[], &[]]);
    d.edit(&d.clips[..1], json!({"sharpening": 40, "look": "clean_cinema"}));
    d.edit(&d.clips, json!({"sharpening_radius": 2.0, "look_amount": 60}));
    let v = |i: usize, k: &str| pn_commands::tools::photo_effects::value(&d.clip(i).fx, k);
    assert_eq!((v(0, "sharpening_radius"), v(1, "sharpening")), (2.0, 0.0));
    assert!((pn_commands::tools::photo_looks::now(&d.clip(0)).1 - 0.6).abs() < 1e-3);
    // where none has it, that is said
    let e = d.f.no("photo", json!({"op": "edit", "ids": d.clips[1..], "values": {"sharpening_radius": 2.0}}));
    assert!(e.contains("sharpening comes first"), "{e}");
}
/// Turned by a quarter each turns from how it lies, a mirrored one as it is seen; a crop that is moved is moved in each.
#[test]
fn turned_and_cropped_from_how_each_lies() {
    let d = desk("lies", &[&[], &[], &[]]);
    d.edit(&d.clips[1..2], json!({"turn": 90}));
    d.edit(&d.clips[2..], json!({"flip_h": true}));
    d.edit(&d.clips, json!({"turn": {"add": 90}}));
    let p = d.f.app.engine.doc.snapshot();
    let turn: Vec<u16> = (0..3).map(|i| p.media[&d.clip(i).media].decode.turn).collect();
    assert_eq!(turn, [90, 180, 270]);
    let d = desk("crop", &[&[], &[]]);
    d.edit(&d.clips[..1], json!({"crop": [0.1, 0.1, 0.5, 0.5]}));
    d.edit(&d.clips[1..], json!({"crop": [0.4, 0.2, 0.5, 0.5]}));
    let o = d.edit(&d.clips, json!({"crop": {"add": [0.2, 0.1, 0.0, 0.0]}}));
    let at = |i: usize, k: usize| o["photos"][i]["crop"][k].as_f64().unwrap();
    assert!((at(0, 0) - 0.3).abs() < 0.002 && (at(0, 1) - 0.2).abs() < 0.002, "{o}");
    assert!((at(1, 0) - 0.5).abs() < 0.002 && (at(1, 1) - 0.3).abs() < 0.002 && (at(1, 2) - 0.5).abs() < 0.002, "as far as it has room: {o}");
}
/// A set was taken with one lens: what is done about it is done to all of it, unless one photo is meant. How a photo stands is its own.
#[test]
fn a_set_has_one_lens() {
    let d = desk("lens", &[&[], &[], &[]]);
    d.f.call("grade_group", json!({"op": "add", "clips": d.clips[..2], "name": "G", "timeline": "A"}));
    let sc = pn_model::schemas::clip_video();
    let of = |k: usize| (0..3).map(|i| d.clip(i).video.f(sc, k, pn_base::Time::ZERO)).collect::<Vec<_>>();
    use pn_model::schemas::cv;
    let o = d.edit(&d.clips[..1], json!({"distortion": 20, "vertical": 3}));
    assert!(of(cv::DISTORT) == [0.2, 0.2, 0.0] && of(cv::PITCH) == [3.0, 0.0, 0.0], "{:?} {o}", of(cv::DISTORT));
    d.photo(json!({"op": "edit", "ids": d.clips[..1], "alone": true, "values": {"distortion": 40}}));
    assert_eq!(of(cv::DISTORT), [0.4, 0.2, 0.0]);
}
/// The second term of the lens (Edge distortion) the same: of the whole set unless one photo is meant, so much more where it is said so, within -100..100, what is
/// left of each has no empty corner, and one step goes back.
#[test]
fn a_set_has_one_lens_at_its_edges_too() {
    let d = desk("lens-edge", &[&[], &[], &[]]);
    d.f.call("grade_group", json!({"op": "add", "clips": d.clips[..2], "name": "G", "timeline": "A"}));
    use pn_model::schemas::cv;
    let sc = pn_model::schemas::clip_video();
    let of = |k: usize| (0..3).map(|i| d.clip(i).video.f(sc, k, pn_base::Time::ZERO)).collect::<Vec<_>>();
    let crops = || (0..3).map(|i| d.clip(i).video.get(sc, cv::CROP, pn_base::Time::ZERO)).collect::<Vec<_>>();
    let was = crops();
    let o = d.edit(&d.clips[..1], json!({"edge_distortion": 30}));
    assert!(of(cv::DISTORT_EDGE) == [0.3, 0.3, 0.0] && of(cv::DISTORT) == [0.0; 3], "{:?} {o}", of(cv::DISTORT_EDGE));
    let now = crops();
    assert!(now[0].iter().all(|v| *v > 1.0) && now[1].iter().all(|v| *v > 1.0) && now[2] == was[2], "what is left has no empty corner: {now:?}");
    d.photo(json!({"op": "edit", "ids": d.clips[..1], "alone": true, "values": {"edge_distortion": -20}}));
    assert_eq!(of(cv::DISTORT_EDGE), [-0.2, 0.3, 0.0]);
    d.photo(json!({"op": "edit", "ids": d.clips[..1], "alone": true, "values": {"edge_distortion": {"add": 10}}}));
    assert!((of(cv::DISTORT_EDGE)[0] + 0.1).abs() < 1e-6, "{:?}", of(cv::DISTORT_EDGE));
    d.f.undo();
    assert_eq!(of(cv::DISTORT_EDGE), [-0.2, 0.3, 0.0], "one step");
    let e = d.f.no("photo", json!({"op": "edit", "ids": d.clips[..1], "values": {"edge_distortion": 150}}));
    assert!(e.contains("edge_distortion is from -100 to 100"), "{e}");
}
/// What is drawn over the first lies in all of them; as long as it is a copy it is the same mask. Found things are the same as what they are.
#[test]
fn masks_that_are_copies_are_the_same() {
    let d = desk("masks", &[&[], &[], &[]]);
    let line = json!([[0.5, 0.2], [0.5, 0.6]]);
    let o = d.photo(json!({"op": "mask", "ids": d.clips, "part": "linear", "points": line}));
    assert_eq!(o["masks"].as_array().map(Vec::len), Some(3), "{o}");
    let m = d.masks(0)[0];
    assert_eq!((d.same(m, 1), d.same(m, 2)), (Some(d.masks(1)[0].1), Some(d.masks(2)[0].1)));
    // what it does may differ, where it lies may not
    d.f.call("param_set", json!({"target": format!("node:{}/{}", d.masks(1)[0].0, d.masks(1)[0].1), "timeline": "A", "values": {"exposure": -1}}));
    let w = d.clip(2).grade.as_ref().unwrap().node(d.masks(2)[0].1).unwrap().windows[0].id;
    d.f.call("param_set", json!({"target": format!("window:{w}"), "timeline": "A", "values": {"center": [0.3, 0.3]}}));
    assert!(d.same(m, 1).is_some() && d.same(m, 2).is_none());
    // another one that nobody copied; strokes of a brush likewise
    let one = |i: usize, v: Value| d.photo(json!({"op": "mask", "ids": [d.clips[i]], "part": "brush", "points": v, "radius": 0.05}));
    one(0, json!([[0.2, 0.2], [0.3, 0.2]]));
    one(1, json!([[0.6, 0.2], [0.7, 0.2]]));
    assert_eq!(d.same(d.masks(0)[1], 1), None, "each was painted by itself");
    d.photo(json!({"op": "paste", "from": d.clips[0], "ids": [d.clips[2]], "what": ["masks"]}));
    assert!(d.same(d.masks(0)[1], 2).is_some(), "pasted it is a copy");
    // a range by its values, however many pieces are added to all of them at once
    let o = d.photo(json!({"op": "mask", "ids": d.clips, "part": "light", "tones": [0.2, 0.5]}));
    let all: Vec<&str> = o["masks"].as_array().unwrap().iter().map(|m| m["mask"].as_str().unwrap()).collect();
    let range = *d.masks(0).last().unwrap();
    assert!(d.same(range, 1) == d.masks(1).last().map(|x| x.1));
    d.photo(json!({"op": "mask", "ids": d.clips, "mask": all[0], "also": all[1..], "join": "subtract", "part": "radial", "points": [[0.5, 0.5], [0.6, 0.6]]}));
    assert!((0..3).all(|i| d.clip(i).grade.as_ref().unwrap().node(d.masks(i).last().unwrap().1).unwrap().windows.len() == 1));
    assert!(d.same(range, 2).is_some());
}
/// A colour that is pressed in one photo is that colour in the others, whatever they have at that place.
#[test]
fn a_range_of_colour_is_of_the_photo_that_was_pressed() {
    let d = desk("range", &[&[(0, 0.27)], &[(1, 0.7)]]);
    d.photo(json!({"op": "mask", "ids": d.clips, "part": "color", "points": [[0.27, CHEST]]}));
    assert!(d.same(d.masks(0)[0], 1).is_some());
}
/// A range of colour or light is where a mask works: R takes back what it does, and the mask stays. (Seen by somebody: its chip vanished.)
#[test]
fn a_range_stays_when_its_values_go_back() {
    let d = desk("reset", &[&[]]);
    let o = d.photo(json!({"op": "mask", "ids": d.clips, "part": "light", "tones": [0.2, 0.5], "values": {"exposure": -1}}));
    let was = d.clip(0).grade.as_ref().unwrap().node(d.masks(0)[0].1).unwrap().params.clone();
    d.f.call("grade", json!({"op": "reset", "node": o["mask"], "timeline": "A"}));
    let m = d.masks(0);
    assert_eq!(m.len(), 1, "it is a mask still");
    let c = d.clip(0);
    let now = &c.grade.as_ref().unwrap().node(m[0].1).unwrap().params;
    let s = pn_model::schemas::node();
    let get = |p: &pn_model::ParamSet, k: &str| p.get(s, s.find(k).unwrap(), pn_base::Time::ZERO);
    assert_eq!((get(now, "exposure")[0], get(now, "qual_lum")), (0.0, get(&was, "qual_lum")));
    // on film the key of a node is one of its values, as ever
    let film = format!("node:{}/1", &d.f.clip[5..]);
    d.f.call("param_set", json!({"target": film, "values": {"qual_on": true, "exposure": -1}}));
    d.f.call("grade", json!({"op": "reset", "node": film}));
    let p = d.f.app.engine.doc.snapshot();
    let id: Id = d.f.clip[5..].parse().unwrap();
    let c = p.sequences.values().find_map(|q| q.clip(id)).unwrap();
    assert!(!parts::ranged(&c.grade.as_ref().unwrap().nodes[0]));
}
/// One person who is pressed is found in all photos that are named; those without them get no mask.
#[test]
fn one_person_in_photos_of_no_set() {
    let d = desk("person", &[&[(0, 0.27), (1, 0.73)], &[(0, 0.66), (1, 0.3)], &[(1, 0.3)]]);
    let was = d.out();
    let o = d.photo(json!({"op": "mask", "ids": d.clips, "part": "person", "points": [[0.27, CHEST]], "values": {"exposure": 1.0}}));
    assert_eq!(o["masks"].as_array().map(Vec::len), Some(2), "{o}");
    let now = d.out();
    for (i, he, other) in [(0, 0.27, 0.73), (1, 0.66, 0.3)] {
        let (a, b) = (moved(&was[i], &now[i], he, CHEST), moved(&was[i], &now[i], other, CHEST));
        assert!(a > 0.08 && b < 0.02, "photo {i}: {a} {b}");
    }
    assert!(d.masks(2).is_empty() && d.same(d.masks(0)[0], 1) == Some(d.masks(1)[0].1));
    // masks of people that were made one by one: they are compared, and then it is known
    let one = |i: usize, x: f32| d.photo(json!({"op": "mask", "ids": [d.clips[i]], "part": "person", "points": [[x, CHEST]]}));
    one(0, 0.73);
    one(1, 0.3);
    one(2, 0.3);
    let (m, p) = (d.masks(0)[1], d.f.app.engine.doc.snapshot());
    let there: Vec<Id> = [1, 2].map(|i| d.clips[i][5..].parse().unwrap()).to_vec();
    assert_eq!((d.same(m, 1), d.same(m, 2)), (None, None), "nobody looked yet");
    let who = parts::strangers(&p, m.0, m.1, &there);
    assert!(who.len() >= 2, "{who:?}");
    who.into_iter().for_each(|(a, b)| drop(parts::meet_two(&p, a, b).unwrap()));
    assert_eq!((d.same(m, 1), d.same(m, 2)), (Some(d.masks(1)[1].1), Some(d.masks(2)[0].1)));
    assert_eq!(d.same(d.masks(1)[0], 2), None, "he is not the other one");
    assert!(parts::strangers(&p, m.0, m.1, &there).is_empty());
}
/// A place is repaired in every photo that is named, and what was made together goes together.
#[test]
fn repairs_of_several_photos() {
    let d = desk("repair", &[&[(0, 0.3)], &[(0, 0.3)], &[(1, 0.6)]]);
    let o = d.photo(json!({"op": "repair", "ids": d.clips, "how": "heal", "points": [[0.8, 0.2]], "radius": 0.02}));
    assert_eq!(o["repaired"].as_array().map(Vec::len), Some(3), "{o}");
    d.photo(json!({"op": "repair", "ids": d.clips[2..], "how": "heal", "points": [[0.2, 0.2]], "radius": 0.02}));
    let spots = |i: usize| pn_commands::tools::photo_repair::of(&d.clip(i));
    d.photo(json!({"op": "repair", "ids": d.clips, "spot": 1, "off": true}));
    assert_eq!((0..3).map(|i| spots(i).iter().map(|s| s.off).collect::<Vec<_>>()).collect::<Vec<_>>(), [vec![true], vec![true], vec![true, false]]);
    d.photo(json!({"op": "repair", "ids": d.clips, "spot": 1, "remove_it": true}));
    assert_eq!((0..3).map(|i| spots(i).len()).collect::<Vec<_>>(), [0, 0, 1]);
}
