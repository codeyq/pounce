//! The identity of pictures: whatever changes a pixel changes the key. Every parameter of every schema and every value a project file can hold is
//! changed, and pictures are compared with keys. What cannot be seen leaves the key alone, or kept pictures would be of little use.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::gpu;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::identity::{Identity, Key, Unkeyed};
use pn_render::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock};

const R: FrameRate = FrameRate::new(24, 1);
const W: u32 = 96;
const H: u32 = 54;
fn f(n: i64) -> Time {
    R.from_frame(n)
}
/// Frames that differ by file and by moment.
fn frames(n: &Need) -> Option<FrameRef> {
    static M: OnceLock<Mutex<HashMap<u64, FrameRef>>> = OnceLock::new();
    let i = R.to_frame(n.t) + n.step as i64;
    let k = hash64(format!("{} {} {i}", n.path, n.stream).as_bytes(), 1);
    let mut g = M.get_or_init(Default::default).lock().unwrap();
    Some(
        g.entry(k)
            .or_insert_with(|| {
                let d = (k % 97) as f32 / 97.0;
                let p = Pic::from_fn(W as usize, H as usize, |x, y, px, py| {
                    let n = vnoise(x * 6.0 + d * 40.0, y * 6.0, (k % 251) as u32)
                        + 0.04 * vnoise(px as f32 * 0.9, py as f32 * 0.9, 3 + (k % 13) as u32);
                    [(0.15 + 0.7 * x * 0.56) * (0.6 + 0.4 * n), 0.2 + 0.5 * y * n + 0.1 * d, 0.25 + 0.5 * (1.0 - y) * (0.5 + 0.5 * n), 1.0]
                });
                frame_rgba_at(&p, i, f(i))
            })
            .clone(),
    )
}
#[derive(Clone)]
struct Seen {
    px: Vec<[u32; 4]>,
    /// Why there is none.
    none: Option<String>,
    key: Result<Identity, Unkeyed>,
}
fn look(p: &ProjectRef, seq: Id, t: Time, o: &RenderOpts) -> Seen {
    let plan = Plan::build(p, p.seq(seq).expect("timeline"), t, o);
    // what cannot be drawn (a size no GPU has) is no picture
    // (as a render does it: a GPU that another program brings to a halt throws away what everybody has on it. On 6 December 2026 that was taken for another picture)
    let (px, none) = match pn_gpu::lost::retried(&|| false, || render_image(&gpu().main, &plan, &frames)) {
        Ok((i, _)) => (i.px.iter().map(|p| p.map(f32::to_bits)).collect(), None),
        Err(e) => (vec![], Some(format!("{e:#}"))),
    };
    Seen { px, none, key: plan.identity() }
}
fn key(p: &Project, seq: Id, t: Time) -> Key {
    let p = Arc::new(p.clone());
    Plan::build(&p, p.seq(seq).unwrap(), t, &opts(W, H)).identity().unwrap().key
}
/// Pictures differ, and keys do not.
fn wrong(a: &Seen, b: &Seen) -> bool {
    matches!((&a.key, &b.key), (Ok(x), Ok(y)) if x.key == y.key) && a.px != b.px
}
/// How they differ, in words.
fn told(a: &Seen, b: &Seen) -> String {
    if let Some(e) = a.none.as_ref().or(b.none.as_ref()) {
        return format!("no picture: {e}");
    }
    let d = |x: &u32, y: &u32| (f32::from_bits(*x) - f32::from_bits(*y)).abs();
    let (n, most) = a.px.iter().flatten().zip(b.px.iter().flatten()).filter(|(x, y)| x != y).fold((0, 0f32), |(n, m), (x, y)| (n + 1, m.max(d(x, y))));
    format!("{n} of {} values, by {most} at the most", a.px.len() * 4)
}
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn value(&mut self, d: &ParamDef) -> [f32; 4] {
        std::array::from_fn(|i| if i >= d.ty.comps() { 0.0 } else { self.one(d) })
    }
    fn one(&mut self, d: &ParamDef) -> f32 {
        match d.ty {
            ParamType::Bool => (self.next() > 0.5) as u8 as f32,
            ParamType::Int | ParamType::Choice => (d.smin + self.next() * (d.smax - d.smin)).round(),
            _ => d.smin + self.next() * (d.smax - d.smin),
        }
    }
}
fn set(s: &mut ParamSet, schema: &'static ParamSchema, d: &ParamDef, v: [f32; 4], rng: &mut Rng) {
    if d.ty == ParamType::Str {
        s.set_text(d.id, ["", "Pounce", "光", "12\n34"][(rng.next() * 3.99) as usize]);
    } else {
        let _ = s.set(schema, d.id, v, None);
    }
}
fn media(p: &mut Project, name: &str) -> Id {
    let v = VideoStream {
        width: W,
        height: H,
        coded_w: W,
        coded_h: H,
        par: 1.0,
        rate: R,
        frames: 2400,
        duration: f(2400),
        bit_depth: 10,
        chroma: 444,
        ..Default::default()
    };
    let info =
        MediaInfo { video: vec![v], duration: f(2400), color_space: "slog3-sgamut3cine".into(), range_hint: -1, ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/no/{name}"), info, ..Default::default() })
}
fn timeline(p: &mut Project, video: Vec<Vec<Clip>>) -> Id {
    let video = video
        .into_iter()
        .map(|v| Arc::new(Track { id: p.new_id(), clips: v.into_iter().map(Arc::new).collect(), ..Default::default() }))
        .collect();
    p.add_sequence(Sequence { width: W, height: H, rate: R, video, ..Default::default() })
}
/// Where a schema's parameters live, in a project that shows them.
fn places() -> Vec<(String, &'static ParamSchema, Box<dyn Fn(&ParamSet) -> (Project, Id, Time)>)> {
    let mut v: Vec<(String, &'static ParamSchema, Box<dyn Fn(&ParamSet) -> (Project, Id, Time)>)> = vec![];
    let base = || {
        let mut p = Project::default();
        let m = media(&mut p, "a");
        let c = Clip { id: p.new_id(), media: m, dur: f(200), src_in: f(100), ..Default::default() };
        (p, c)
    };
    v.push((
        "clip".into(),
        schemas::clip_video(),
        Box::new(move |s| {
            let (mut p, c) = base();
            let below = Clip {
                id: p.new_id(),
                kind: ClipKind::Generator,
                generator: "solid".into(),
                dur: f(200),
                fade_in: f(40),
                ..Default::default()
            };
            let q = timeline(&mut p, vec![vec![below], vec![Clip { video: s.clone(), fade_in: f(80), ..c }]]);
            (p, q, f(50))
        }),
    ));
    for x in schemas::VIDEO_FX {
        v.push((
            format!("fx {}", x.id),
            x,
            Box::new(move |s| {
                let (mut p, c) = base();
                let mut e = Effect { params: s.clone(), ..Effect::new(900, x.id) };
                // (what works in outlines has one)
                if ["patch", "remove"].contains(&x.id) {
                    let at = [[0.3, 0.3], [0.5, 0.3], [0.5, 0.6], [0.3, 0.6]].map(|p: [f32; 2]| pn_model::vector::VPoint::corner(p[0], p[1]));
                    e.masks = vec![Arc::new(pn_model::vector::VShape::new(901, at.to_vec()))]
                }
                let below =
                    Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: f(200), ..Default::default() };
                let q = timeline(&mut p, vec![vec![below], vec![Clip { fx: vec![e], ..c }]]);
                (p, q, f(50))
            }),
        ));
        // (as nodes of a grade these do nothing, and say so)
        if ["dust", "repair_frame", "remove", "patch"].contains(&x.id) {
            continue;
        }
        v.push((
            format!("node {}", x.id),
            x,
            Box::new(move |s| {
                let (mut p, c) = base();
                let n = Node { id: 1, kind: NodeType::Fx, fx: x.id.into(), params: s.clone(), ..Default::default() };
                let q = timeline(
                    &mut p,
                    vec![vec![Clip { grade: Some(Arc::new(Grade { nodes: vec![n], output: 1, ..Default::default() })), ..c }]],
                );
                (p, q, f(50))
            }),
        ));
    }
    for x in schemas::TRANSITIONS.iter().filter(|x| x.id != "audio_fade") {
        v.push((
            format!("transition {}", x.id),
            x,
            Box::new(move |s| {
                let (mut p, c) = base();
                let m = media(&mut p, "b");
                let tr = Transition { kind: x.id.into(), dur: f(40), params: s.clone(), ..Default::default() };
                let b = Clip { id: p.new_id(), media: m, start: f(200), dur: f(200), src_in: f(300), head: Some(tr), ..Default::default() };
                let q = timeline(&mut p, vec![vec![c, b]]);
                (p, q, f(195))
            }),
        ));
    }
    for x in schemas::GENERATORS {
        v.push((
            format!("generator {}", x.id),
            x,
            Box::new(move |s| {
                let mut p = Project::default();
                let c = Clip {
                    id: p.new_id(),
                    kind: ClipKind::Generator,
                    generator: x.id.into(),
                    gen_params: s.clone(),
                    dur: f(200),
                    ..Default::default()
                };
                let q = timeline(&mut p, vec![vec![c]]);
                (p, q, f(50))
            }),
        ));
    }
    v.push((
        "title".into(),
        schemas::title(),
        Box::new(move |s| {
            let mut p = Project::default();
            let mut g = s.clone();
            if g.text("text").is_empty() {
                g.set_text("text", "Titel 12")
            }
            let c = Clip { id: p.new_id(), kind: ClipKind::Title, gen_params: g, dur: f(60), ..Default::default() };
            let q = timeline(&mut p, vec![vec![c]]);
            (p, q, f(8))
        }),
    ));
    let graded = move |n: Node, more: Vec<Node>, out: Id| {
        let (mut p, c) = base();
        let g = Grade { nodes: [vec![n], more].concat(), output: out, ..Default::default() };
        let q = timeline(&mut p, vec![vec![Clip { grade: Some(Arc::new(g)), ..c }]]);
        (p, q, f(50))
    };
    v.push((
        "corrector".into(),
        schemas::node(),
        Box::new(move |s| {
            // with what its keys, shares and strengths are of
            let line = |a: f32, b: f32| Curves { y: vec![[0.0, a], [1.0, b]], ..Default::default() };
            let warp = vec![WarpPoint { from: [0.6, 0.3], to: [0.7, 0.3], range: 1.0, ..Default::default() }, WarpPoint { plane: WarpPlane::ChromaLuma, from: [0.0, 0.5], to: [0.0, 0.6], range: 1.0, ..Default::default() }];
            graded(Node { id: 1, params: s.clone(), curves: line(0.0, 0.9), shapes: vec![line(0.1, 0.9), line(0.0, 0.7)], warp, lut: "builtin:teal_orange".into(), ..Default::default() }, vec![], 1)
        }),
    ));
    v.push((
        "transform node".into(),
        schemas::transform_node(),
        Box::new(move |s| graded(Node { id: 1, kind: NodeType::Transform, params: s.clone(), ..Default::default() }, vec![], 1)),
    ));
    v.push((
        "mixer".into(),
        schemas::layer(),
        Box::new(move |s| {
            let mut a = Node { id: 2, ..Default::default() };
            a.params.set_f(schemas::node(), "exposure", 1.0).unwrap();
            graded(Node { id: 1, kind: NodeType::Layer, inputs: vec![0, 2], params: s.clone(), ..Default::default() }, vec![a], 1)
        }),
    ));
    v.push((
        "window".into(),
        schemas::window(),
        Box::new(move |s| {
            let w = Window { id: 5, params: s.clone(), ..Default::default() };
            let mut n = Node { id: 1, windows: vec![w], ..Default::default() };
            n.params.set_f(schemas::node(), "exposure", 1.0).unwrap();
            graded(n, vec![], 1)
        }),
    ));
    v
}
/// Every parameter of every schema, from several states of the others.
#[test]
fn every_parameter() {
    // (effects that go by the depth of a recording have one)
    deep();
    let (mut tried, mut seen, mut wrongs) = (BTreeSet::new(), BTreeSet::new(), vec![]);
    let o = opts(W, H);
    for (name, schema, build) in places() {
        // a table with many switches needs more states until what they switch is seen
        for round in 0..if schema.defs.len() > 60 { 14 } else { 3u64 } {
            let mut rng = Rng(hash64(name.as_bytes(), round));
            let mut base = ParamSet::default();
            if round > 0 {
                for d in schema.defs {
                    if rng.next() < 0.5 {
                        let v = rng.value(d);
                        set(&mut base, schema, d, v, &mut rng)
                    }
                }
                // (what moves a picture out of its frame hides the rest)
                if round % 2 == 0 {
                    ["position", "zoom", "pitch", "yaw", "input_position", "input_zoom", "input_pitch", "input_yaw"].iter().for_each(|i| base.reset(i));
                }
            }
            // (what goes by what is found is told what that is)
            if let Some(Value::Object(v)) = found_active(schema.id) {
                v.iter().for_each(|(k, x)| base.set_json(schema, k, x, None).unwrap())
            }
            // (without a configuration its correction is all that it has)
            if schema.id == "ocio" {
                base.set(schema, "mode", [4.0, 0.0, 0.0, 0.0], None).unwrap()
            }
            let (p, q, t) = build(&base);
            let before = look(&Arc::new(p), q, t, &o);
            for d in schema.defs {
                let id = format!("{name}.{}", d.id);
                tried.insert(id.clone());
                for _ in 0..2 {
                    let mut s = base.clone();
                    let v = rng.value(d);
                    set(&mut s, schema, d, v, &mut rng);
                    let (p, q, t) = build(&s);
                    let after = look(&Arc::new(p), q, t, &o);
                    if after.px != before.px {
                        seen.insert(id.clone());
                    }
                    if wrong(&before, &after) {
                        wrongs.push(id.clone())
                    }
                }
            }
        }
    }
    assert!(wrongs.is_empty(), "another picture under the same key: {wrongs:?}");
    // the test sees what it changes
    let quiet: Vec<&String> = tried.difference(&seen).collect();
    eprintln!("{} of {} parameters were seen in pictures; not: {quiet:?}", seen.len(), tried.len());
    assert!(seen.len() * 10 >= tried.len() * 8, "only {} of {}", seen.len(), tried.len());
}
/// Keyframes: far ones, near ones, disabled ones; the picture never changes without the key.
#[test]
fn every_keyframe() {
    let (o, mut wrongs, mut far, mut same) = (opts(W, H), vec![], 0, 0);
    for (name, schema, build) in places() {
        let mut rng = Rng(hash64(name.as_bytes(), 77));
        for d in schema.defs.iter().filter(|d| d.ty != ParamType::Str) {
            let (_, _, at) = build(&ParamSet::default());
            let mut base = ParamSet::default();
            // the others stand somewhere, so that this one has something to do
            for e in schema.defs.iter().filter(|e| e.id != d.id) {
                if rng.next() < 0.3 {
                    let v = rng.value(e);
                    set(&mut base, schema, e, v, &mut rng)
                }
            }
            let keys: Vec<Keyframe> = [-200, -90, -36, -5, 0, 7, 30, 80, 190]
                .iter()
                .map(|n| Keyframe::vec(at + f(*n), rng.value(d)).with(if rng.next() < 0.5 { Interp::Bezier } else { Interp::Linear }))
                .collect();
            let of = |k: Vec<Keyframe>| {
                let mut s = base.clone();
                let _ = s.set_keys(schema, d.id, k);
                let (p, q, t) = build(&s);
                look(&Arc::new(p), q, t, &o)
            };
            // what repeats outside of keyframes that all lie before the moment, or after it: other ways, other keyframes and other moments of it
            let again = |k: &[Keyframe], around: Around, by: i64| {
                let mut s = base.clone();
                let _ = s.set_keys(schema, d.id, k.iter().map(|k| Keyframe { t: k.t + f(by), ..*k }).collect());
                let _ = s.set_around(schema, d.id, around);
                let (p, q, t) = build(&s);
                look(&Arc::new(p), q, t, &o)
            };
            let side = if rng.next() < 0.5 { -300 } else { 400 };
            let few: Vec<Keyframe> = keys[3..6].to_vec();
            let way = |w: Again| Around { before: w, after: w };
            if rng.next() < 0.4 {
                let mut seen: Vec<Seen> = [Again::Stay, Again::Loop, Again::PingPong, Again::Relative].into_iter().map(|w| again(&few, way(w), side)).collect();
                seen.extend([1, 3, 10].map(|by| again(&few, way(Again::Loop), side + by)));
                // which of the keyframes is near the moment is the way's to say
                for i in 0..few.len() {
                    let mut other = few.clone();
                    other[i].v = rng.value(d);
                    seen.push(again(&other, way(Again::Loop), side));
                }
                for (i, a) in seen.iter().enumerate() {
                    for (j, b) in seen[..i].iter().enumerate() {
                        if wrong(a, b) {
                            wrongs.push(format!("{name}.{} repeats {j} {i}", d.id))
                        }
                    }
                }
            }
            let before = of(keys.clone());
            for i in 0..keys.len() {
                let mut k = keys.clone();
                match i % 3 {
                    0 => k[i].v = rng.value(d),
                    1 => k[i].off = true,
                    _ => {
                        k.remove(i);
                    }
                }
                let after = of(k);
                if i == 0 || i == 8 {
                    far += 1;
                    same += (before.key == after.key) as u32;
                }
                if wrong(&before, &after) {
                    wrongs.push(format!("{name}.{} key {i}", d.id))
                }
            }
        }
    }
    assert!(wrongs.is_empty(), "another picture under the same key: {wrongs:?}");
    // titles, generators and transitions count all of their keyframes; everything else only those around the moment
    assert!(same * 2 > far, "{same} of {far} far changes left the key alone");
}
// ------------------------------------------------------------------ everything a project file can hold
/// A timeline with one of everything. Structures are written out field by field: a new field has to be given a value here.
fn everything() -> (Project, Id) {
    let mut p = Project::default();
    let (a, b, c) = (media(&mut p, "a"), media(&mut p, "b"), media(&mut p, "c"));
    for (i, id) in [a, b, c].into_iter().enumerate() {
        let m = p.media_mut(id).unwrap();
        *m = MediaItem {
            id,
            name: m.name.clone(),
            path: m.path.clone(),
            info: MediaInfo { file_size: 5, mtime_ns: 6, fingerprint: 7 + i as u64, ..m.info.clone() },
            bin: 0,
            label: LabelColor::Blue,
            flags: vec![LabelColor::Pink],
            rating: 2,
            notes: "n".into(),
            keywords: vec!["k".into()],
            mark_in: Some(f(3)),
            mark_out: Some(f(900)),
            sound_in: Some(f(2)),
            sound_out: Some(f(901)),
            color_space_override: "slog3-sgamut3".into(),
            range_override: Some(true),
            exposure: 0.25,
            pipeline: ColorPipeline {
                mode: PipelineMode::Managed,
                lut: "builtin:teal_orange".into(),
                lut_input: "rec709".into(),
                lut_output: "rec709".into(),
                lut_mix: 0.8,
                look: "builtin:teal_orange".into(),
                look_mix: 0.5,
                hdr: None,
                late_blue: false,
            },
            channel_mode: 1,
            channel_order: vec![2, 1],
            proxy_path: "/no/proxy".into(),
            order: 2.5,
            transcripts: vec![Arc::new(Transcript { language: "en".into(), ..Default::default() })],
            measured: vec![],
            seen: vec![],
            fields: [("scene".to_string(), "4".to_string())].into(),
            good: true,
            limit: Some([f(1), f(950)]),
            decode: Decode { par: 10_000, turn: 0, start_tc: Some(90_000), ..Default::default() },
            original: Some(Arc::new(Clip::default())),
            original_in: Some(f(2)),
            photo: Some(Arc::new(Clip::default())),
            grades: vec![],
            default_grade: String::new(),
            mattes: vec![pn_model::mattes::Attached { media: b, channel: "red".into(), offset: Some(2) }],
            synced: vec![SyncedSound { media: a, ..Default::default() }],
            offline: false,
            proxy_gone: false,
            replaced: None,
            // (only beside `decode` in a file: never held)
            eye_beside: None,
            fisheye_beside: false,
            fov_beside: 0,
            curve_beside: false,
            processor_beside: Default::default(),
            fisheye_set_aside: false,
            hdr_beside: None,
            hdrs_beside: None,
            grew: None,
            growing: true,
            by_ai: Default::default(),
        };
    }
    let ns = schemas::node();
    let mut n1 = Node {
        id: 1,
        kind: NodeType::Corrector,
        label: "l".into(),
        color: LabelColor::Teal,
        enabled: true,
        held: false,
        pos: [3.0, 4.0],
        inputs: vec![0],
        key_in: 0,
        params: ParamSet::default(),
        curves: Curves {
            y: vec![[0.0, 0.05], [0.5, 0.55], [1.0, 1.0]],
            r: vec![[0.0, 0.0], [1.0, 0.95]],
            g: vec![[0.0, 0.0], [1.0, 0.97]],
            b: vec![[0.0, 0.02], [1.0, 1.0]],
            hue_hue: vec![[0.1, 0.52], [0.6, 0.48]],
            hue_sat: vec![[0.1, 0.6], [0.6, 0.45]],
            hue_lum: vec![[0.1, 0.52], [0.6, 0.48]],
            lum_sat: vec![[0.1, 0.55], [0.6, 0.45]],
            sat_sat: vec![[0.1, 0.55], [0.6, 0.45]],
            sat_lum: vec![[0.1, 0.52], [0.6, 0.48]],
        },
        windows: vec![Window {
            id: 11,
            kind: WindowType::Polygon,
            name: "w".into(),
            disabled: false,
            invert: true,
            op: MaskOp::Add,
            params: ParamSet::default(),
            points: vec![[0.2, 0.2], [0.8, 0.3], [0.5, 0.9]],
            shapes: vec![vec![[0.2, 0.2], [0.8, 0.3], [0.5, 0.9]], vec![[0.3, 0.2], [0.8, 0.4], [0.5, 0.7]]],
            outline: None,
            paint: vec![Arc::new(MaskStroke { points: vec![[0.5, 0.5]], ..Default::default() })],
            on_picture: 1.5,
            raw: None,
            pressed_beside: vec![],
        }],
        lut: "builtin:teal_orange".into(),
        lut_mix: 0.6,
        fx: String::new(),
        // (what it covers is never seen: what it does is)
        hides: String::new(),
        strokes: vec![],
        shapes: vec![Curves { y: vec![[0.0, 0.1], [1.0, 0.9]], ..Default::default() }, Curves { y: vec![[0.0, 0.0], [1.0, 1.0]], ..Default::default() }],
        warp: vec![WarpPoint { from: [0.1, 0.5], to: [0.15, 0.4], ..Default::default() }],
        shared: String::new(),
        shared_at: Time::ZERO,
        locked: false,
        inside: 0,
        late_blue: true,
        output: 0,
    };
    n1.params.set_f(ns, "exposure", 0.7).unwrap();
    n1.params.set_keys(ns, "curve_shape", vec![Keyframe::new(f(0), 0.0), Keyframe::new(f(90), 1.0)]).unwrap();
    n1.windows[0].params.set_keys(schemas::window(), "shape", vec![Keyframe::new(f(0), 0.0), Keyframe::new(f(90), 1.0)]).unwrap();
    n1.params
        .set_keys(
            ns,
            "saturation",
            vec![Keyframe::new(f(0), 0.8), Keyframe::new(f(90), 1.4).with(Interp::Bezier), Keyframe::new(f(200), 0.5)],
        )
        .unwrap();
    let mut n2 = Node { id: 2, kind: NodeType::Fx, inputs: vec![1], fx: "film_grain".into(), ..Default::default() };
    n2.params.set_f(schemas::video_fx("film_grain").unwrap(), "amount", 60.0).ok();
    let grade = Arc::new(Grade {
        name: "g".into(),
        nodes: vec![n1.clone(), n2],
        output: 2,
        pipeline: ColorPipeline { look: "builtin:teal_orange".into(), look_mix: 0.4, ..Default::default() },
        off: false,
        layers: vec![],
        // (only beside the pipeline in a file: never held)
        hdr_beside: None,
    });
    let group = p.new_id();
    let wide = Effect::new(p.new_id(), "vignette");
    p.groups.push(GradeGroup {
        id: group,
        name: "grp".into(),
        pre: None,
        post: Some(Arc::new(Grade { nodes: vec![Node { id: 1, ..n1.clone() }], output: 1, ..Default::default() })),
        // (what is not in use is not seen)
        versions: vec![GroupVersion { name: "two".into(), pre: Some(Arc::new(Grade { nodes: vec![Node { id: 1, ..n1.clone() }], output: 1, ..Default::default() })), post: None }],
        version: "one".into(),
        fx: vec![wide],
        white: None,
        by_ai: Default::default(),
    });
    let mut title = ParamSet::default();
    title.set_text("text", "Text 34");
    title.set_keys(schemas::title(), "size", vec![Keyframe::new(f(0), 80.0), Keyframe::new(f(20), 140.0)]).unwrap();
    let mut video = ParamSet::default();
    video.set(schemas::clip_video(), "zoom", [1.3, 1.2, 0.0, 0.0], None).unwrap();
    video
        .set_keys(schemas::clip_video(), "position", vec![Keyframe::vec(f(0), [0.0; 4]), Keyframe::vec(f(100), [20.0, 8.0, 0.0, 0.0])])
        .unwrap();
    video.set_f(schemas::clip_video(), "motion_blur", 0.6).unwrap();
    let tr = Transition { kind: "film_burn".into(), dur: f(20), align: 0.5, params: ParamSet::default(), off: false, comp: 0, others: None };
    let whole = |id: Id, media: Id, start: i64, p: &mut Project| Clip {
        id,
        link: 0,
        kind: ClipKind::Media,
        media,
        sequence: 0,
        stream: 0,
        input: pn_model::camera_rules::Reading { space: "nlog".into(), full: Some(true), ..Default::default() },
        burn: [("burn_top".to_string(), "x".to_string())].into(),
        angle: 0, comp: 0, runs: vec![],
        connected: Connection::default(),
        name: "c".into(),
        enabled: true,
        off_with: 0,
        label: LabelColor::Pink,
        flags: vec![LabelColor::Teal],
        note: "note".into(),
        role: "music".into(),
        keys_go: KeysGo::Edges,
        keys_from: Some(Arc::new(KeysFrom { base: f(90), len: f(100), shared: false, go: KeysGo::Edges, keys: vec![(f(3), f(4), true)] })),
        start: f(start),
        dur: f(100),
        src_in: f(60),
        speed: 0.5,
        reverse: false,
        freeze: false,
        preserve_pitch: false,
        retime: RetimeMode::Blend,
        flow: Flow { range: FlowRange::Large, quality: FlowQuality::Faster },
        remap: vec![],
        key_origin: f(5),
        video: video.clone(),
        fx: vec![Effect { id: 6000 + id, ..effect("gaussian_blur", json!({})) }, Effect { id: 7000 + id, ..effect("vignette", json!({})) }],
        grade: Some(grade.clone()),
        versions: vec![grade.clone()],
        shared: "Day".into(),
        group: p.groups[0].id,
        by_frame: false,
        way: 0,
        gen_params: ParamSet::default(),
        generator: String::new(),
        stabilization: None,
        audio: ParamSet::default(),
        afx: vec![],
        channel_mode: 2,
        channel_order: vec![2, 0],
        fade_in: f(30),
        fade_out: f(30),
        fade_in_part: Beyond { before: f(3), after: f(4) },
        fade_out_part: Beyond { before: f(5), after: f(6) },
        life: Beyond::default(),
        head: None,
        tail: None,
        markers: vec![Marker { id: 4000 + id, t: f(4), ..Default::default() }],
        data: None,
        words: vec![],
        others: None,
        hdrs_beside: None,
        looked: None,
        shares_beside: None,
        by_ai: Default::default(),
        angle_grade: AngleGrade::Over,
        grade_off: false,
        takes: vec![Take { media, ..Default::default() }],
        take: 0,
        conform_lock: false,
        trims: vec![],
    };
    let ids: Vec<Id> = (0..9).map(|_| p.new_id()).collect();
    let first = whole(ids[0], a, 0, &mut p);
    let second = Clip {
        head: Some(tr.clone()),
        fade_in: Time::ZERO,
        fade_in_part: Beyond::default(),
        remap: vec![
            RemapPoint { t: f(0), src: f(10), interp: Interp::Bezier, ..Default::default() },
            RemapPoint { t: f(150), src: f(90), interp: Interp::Linear, ..Default::default() },
        ],
        ..whole(ids[1], b, 100, &mut p)
    };
    let third = Clip {
        start: f(200),
        dur: f(60),
        speed: 2.0,
        reverse: true,
        retime: RetimeMode::Nearest,
        fade_out: Time::ZERO,
        fade_out_part: Beyond::default(),
        tail: Some(Transition { kind: "wipe".into(), ..tr.clone() }),
        ..whole(ids[2], c, 200, &mut p)
    };
    // a caption whose words light up
    title.set_json(schemas::title(), "word_anim", &json!("highlight"), None).unwrap();
    let words = vec![CaptionWord { t: f(0), dur: f(30), text: "Text".into() }, CaptionWord { t: f(30), dur: f(50), text: "34".into() }];
    let t = Clip { id: ids[3], kind: ClipKind::Title, gen_params: title.clone(), start: f(10), dur: f(80), words, life: Beyond { before: f(7), after: f(9) }, ..Default::default() };
    let counter =
        Clip { id: ids[4], kind: ClipKind::Generator, generator: "timecode".into(), start: f(110), dur: f(60), life: Beyond { before: f(7), after: f(9) }, ..Default::default() };
    let adj = Clip {
        id: ids[5],
        kind: ClipKind::Adjustment,
        start: f(0),
        dur: f(260),
        grade: Some(Arc::new(Grade { nodes: vec![Node { id: 1, ..n1.clone() }], output: 1, ..Default::default() })),
        ..Default::default()
    };
    let inner = Clip { id: ids[6], media: c, dur: f(300), src_in: f(30), ..Default::default() };
    let inner = timeline(&mut p, vec![vec![inner]]);
    let nest = Clip {
        id: ids[7],
        kind: ClipKind::Compound,
        sequence: inner,
        start: f(170),
        dur: f(80),
        video: video.clone(),
        ..Default::default()
    };
    let q = timeline(&mut p, vec![vec![first, second, third], vec![counter, nest], vec![adj], vec![t]]);
    let sub = Clip {
        id: ids[8],
        kind: ClipKind::Title,
        gen_params: {
            let mut g = title.clone();
            g.set_text("text", "unten");
            g
        },
        start: f(20),
        dur: f(60),
        ..Default::default()
    };
    let mut style = ParamSet::default();
    style.set(schemas::title(), "color", [1.0, 0.9, 0.2, 1.0], None).unwrap();
    let tid = p.new_id();
    let s = p.seq_mut(q).unwrap();
    s.subs = vec![Arc::new(Track { id: tid, kind: TrackKind::Subtitle, style, clips: vec![Arc::new(sub)], ..Default::default() })];
    s.grade = Some(Arc::new(Grade { nodes: vec![n1], output: 1, ..Default::default() }));
    (s.start_tc, s.drop_frame) = (f(86400), false);
    // what a timeline has of its own
    (s.scaling, s.output, s.peak_nits, s.loudness) = (1, "display-p3".into(), Some(150.0), Some(-20.0));
    {
        let s = p.seq_mut(inner).unwrap();
        (s.scaling, s.height) = (1, s.height * 2);
    }
    (p.color.peak_nits, p.color.paper_white) = (120.0, 180.0);
    p.next_id = 10_000;
    p.camera_rules =
        vec![CameraRule { matches: "rec709".into(), pipeline: ColorPipeline { look: "builtin:teal_orange".into(), ..Default::default() } }];
    (p, q)
}
const MOMENTS: [i64; 7] = [0, 12, 40, 97, 130, 215, 255];
fn leaves(v: &Value, path: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    match v {
        Value::Object(o) => o.iter().for_each(|(k, v)| {
            path.push(k.clone());
            leaves(v, path, out);
            path.pop();
        }),
        Value::Array(a) => a.iter().enumerate().for_each(|(i, v)| {
            path.push(i.to_string());
            leaves(v, path, out);
            path.pop();
        }),
        _ => {}
    }
    out.push(path.clone())
}
fn at<'a>(v: &'a mut Value, path: &[String]) -> Option<&'a mut Value> {
    path.iter().try_fold(v, |v, k| match v {
        Value::Object(o) => o.get_mut(k),
        Value::Array(a) => k.parse::<usize>().ok().and_then(|i| a.get_mut(i)),
        _ => None,
    })
}
/// Other values than this one; None: to be taken away.
fn others(v: &Value) -> Vec<Option<Value>> {
    let w = |v: Value| Some(v);
    match v {
        Value::Bool(b) => vec![w(json!(!b)), None],
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap();
            vec![w(json!(x + 0.25)), w(json!(x * 0.5)), None]
        }
        Value::Number(n) => {
            let x = n.as_i64().unwrap_or(0);
            vec![w(json!(x + 1)), w(json!(x + f(1).0)), w(json!(x / 2)), w(json!(0)), None]
        }
        Value::String(s) => [
            "",
            "rec709",
            "rec709-g24",
            "davinci-intermediate",
            "filmic",
            "none",
            "bypass",
            "managed",
            "linear",
            "circle",
            "subtract",
            "hold",
            "blend",
            "cross_dissolve",
            "invert",
            "builtin:noir",
            "Other",
        ]
        .iter()
        .filter(|o| **o != s.as_str())
        .map(|o| w(json!(o)))
        .chain([None])
        .collect(),
        Value::Array(a) if !a.is_empty() => {
            vec![w(json!(a[1..])), w(json!(a[..a.len() - 1])), w(json!(a.iter().rev().collect::<Vec<_>>()))]
        }
        Value::Null => vec![w(json!(1)), w(json!(true))],
        _ => vec![None],
    }
}
#[test]
fn every_value_of_a_project() {
    let (p, q) = everything();
    let (changes, seen) = vary(&p, q);
    assert!(changes > 400 && seen.len() > 60, "{changes} {}: {seen:?}", seen.len());
    assert!(["scaling", "output"].iter().all(|k| seen.contains_key(&format!("sequences.{k}"))), "{seen:?}");
}
/// Effects that paint tones look at the picture of an SDR timeline on HDR outputs (fx/paint.rs): a plan of its own, from what the key of this one holds.
#[test]
fn painted_tones_on_hdr_outputs() {
    for (output, kinds) in [("pq", ["tint", "posterize"]), ("hlg", ["invert", "edge_detect"])] {
        let mut p = Project::default();
        p.color.output = output.into();
        p.color.peak_nits = 1000.0;
        let m = media(&mut p, "a");
        let mut n = Node { id: 1, ..Default::default() };
        n.params.set_f(schemas::node(), "exposure", 0.6).unwrap();
        let g = Arc::new(Grade { nodes: vec![n], output: 1, ..Default::default() });
        let fx = |p: &mut Project, kind: &str, mix: f32| {
            let mut e = Effect::new(p.new_id(), kind);
            e.params.set_f(schemas::video_fx(kind).unwrap(), "mix", mix).unwrap();
            e
        };
        let below = Clip { id: p.new_id(), media: m, dur: f(2400), ..Default::default() };
        let c = Clip { id: p.new_id(), media: m, src_in: f(300), dur: f(2400), fx: vec![fx(&mut p, kinds[0], 60.0), fx(&mut p, "gaussian_blur", 100.0)], grade: Some(g), ..Default::default() };
        let adj = Clip { id: p.new_id(), kind: ClipKind::Adjustment, dur: f(2400), fx: vec![fx(&mut p, kinds[1], 70.0)], ..Default::default() };
        let mut c = c;
        c.video.set_f(schemas::clip_video(), "opacity", 70.0).unwrap();
        let q = timeline(&mut p, vec![vec![below], vec![c], vec![adj]]);
        // it is the painted picture that is looked at: without the effects it is another one
        let of = |p: &Project| look(&Arc::new(p.clone()), q, f(40), &opts(W, H));
        for i in [1usize, 2] {
            let mut x = p.clone();
            let t = Arc::make_mut(&mut Arc::make_mut(x.sequences.get_mut(&q).unwrap()).video[i]);
            Arc::make_mut(&mut t.clips[0]).fx[0].enabled = false;
            assert!(of(&x).px != of(&p).px && of(&x).key != of(&p).key, "{output} layer {i}");
        }
        let (changes, seen) = vary(&p, q);
        assert!(changes > 100 && seen.keys().any(|k| k.starts_with("color.")), "{output}: {changes} {seen:?}");
    }
}
/// Changes every value of a project: no other picture has the same key.
fn vary(p: &Project, q: Id) -> (u32, BTreeMap<String, u32>) {
    assert!(validate::validate(p).is_empty(), "{:?}", validate::validate(p));
    let o = opts(W, H);
    let of = |p: &Project| {
        let p = Arc::new(p.clone());
        MOMENTS.map(|n| look(&p, q, f(n), &o))
    };
    let before = of(p);
    // `rested` says how long ago a file was first seen, not what it is: it changes 2.5 s after that, on a busy machine between two looks (seen on
    // 25 November 2026 in `the_way_it_is_rendered`: the same key, rested true and false)
    let key = |l: &Seen| l.key.as_ref().ok().map(|i| i.key);
    // the same project makes the same pictures and keys
    for ((a, b), n) in before.iter().zip(of(p)).zip(MOMENTS) {
        let other = a.px.iter().zip(&b.px).filter(|(x, y)| x != y).count();
        assert!(a.px == b.px && key(a) == key(&b) && a.key.is_ok(), "frame {n}: {other} values differ, keys {:?} {:?}", a.key, b.key);
    }
    let json = serde_json::to_value(p).unwrap();
    let mut all = vec![];
    leaves(&json, &mut vec![], &mut all);
    // what the file holds comes back, or the rest proves nothing
    let again: Project = serde_json::from_value(json.clone()).unwrap();
    assert!(of(&again).iter().zip(&before).all(|(a, b)| a.px == b.px && key(a) == key(b)));
    let (mut wrongs, mut changes, mut seen) = (vec![], 0, BTreeMap::<String, u32>::new());
    // what an agent changes of a picture is in what the film says of who made it (ai-provenance): noted as its step (`by_ai::note`) and read where it
    // is seen (`by_ai::read`), whatever the identity has to read
    let mut unsaid = vec![];
    for path in &all {
        let mut j = json.clone();
        let Some(old) = at(&mut j, path).map(|v| v.clone()) else { continue };
        for new in others(&old) {
            let mut j = json.clone();
            match new.clone() {
                Some(v) => *at(&mut j, path).unwrap() = v,
                None => match at(&mut j, &path[..path.len().saturating_sub(1)]) {
                    Some(Value::Object(o)) if !path.is_empty() => {
                        o.remove(path.last().unwrap());
                    }
                    _ => continue,
                },
            }
            let Ok(x) = serde_json::from_value::<Project>(j) else { continue };
            if x.seq(q).is_none() || x == *p || !validate::validate(&x).is_empty() {
                continue;
            }
            changes += 1;
            let mut noted: Option<Project> = None;
            for (i, (a, b)) in before.iter().zip(of(&x)).enumerate() {
                if a.px != b.px {
                    *seen.entry(path.iter().filter(|s| s.parse::<u64>().is_err()).cloned().collect::<Vec<_>>().join(".")).or_default() += 1;
                    let y = noted.get_or_insert_with(|| {
                        let mut y = x.clone();
                        pn_model::acting_as("agent:t", || by_ai::note(p, &mut y));
                        y
                    });
                    let said = by_ai::read(y, y.seq(q).unwrap(), (f(MOMENTS[i]), f(MOMENTS[i] + 1)), &mut |_, _| {});
                    if !said.iter().any(|d| d.0 == "t") {
                        unsaid.push(format!("{} = {new:?} (was {old}) at frame {}", path.join("."), MOMENTS[i]))
                    }
                }
                if wrong(a, &b) {
                    // (one that is right when it is drawn once more was drawn wrong by chance: no value is left out of the key)
                    let again = look(&Arc::new(x.clone()), q, f(MOMENTS[i]), &o);
                    let again = if a.px == again.px { "right when it is drawn again".into() } else { format!("drawn again: {}", told(a, &again)) };
                    wrongs.push(format!("{} = {new:?} (was {old}) at frame {}: {}; {again}", path.join("."), MOMENTS[i], told(a, &b)))
                }
            }
        }
    }
    assert!(wrongs.is_empty(), "another picture under the same key: {} of {changes}: {:#?}", wrongs.len(), &wrongs[..wrongs.len().min(40)]);
    unsaid.dedup();
    assert!(unsaid.is_empty(), "an agent changed the picture, and what the film says of who made it does not name it: {} of {changes}: {:#?}", unsaid.len(), &unsaid[..unsaid.len().min(40)]);
    eprintln!("{changes} changes of {} values; pictures changed with {} kinds of them", all.len(), seen.len());
    (changes, seen)
}
/// Every medium whose pictures a picture of a timeline reads, by whatever way (its clip's recording, the right eye of a pair, a matte of a node, what a
/// composition or a timeline inside shows), is one whose notes are read where it is seen (`by_ai::read`, the credentials of the film): every frame of a
/// timeline with all of these, as one picture and each eye.
#[test]
fn the_notes_of_what_is_drawn_are_read() {
    let (mut p, q) = everything();
    let ids: Vec<Id> = p.media.keys().copied().collect();
    let (a, b) = (ids[0], ids[1]);
    let right = media(&mut p, "right");
    let matte = media(&mut p, "matte");
    p.media_mut(a).unwrap().decode.right_eye = Some(pn_model::around::RightEye { media: right, offset: Time::ZERO });
    // (a timeline of both eyes: eyes are drawn of it alone)
    p.seq_mut(q).unwrap().stereo = true;
    let s = p.seq(q).unwrap().clone();
    let mut mattes = 0;
    for t in s.tracks() {
        for c in &t.clips {
            let Some(g) = c.grade.clone() else { continue };
            let mut g = (*g).clone();
            if let Some(n) = g.nodes.iter_mut().find(|n| n.kind == NodeType::Corrector) {
                pn_model::mattes::set_matte(n, Some(matte));
                mattes += 1;
                let id = c.id;
                p.clip_mut(q, id).unwrap().grade = Some(Arc::new(g));
            }
        }
    }
    assert!(mattes > 0 && p.media.contains_key(&b));
    for id in p.media.keys().copied().collect::<Vec<_>>() {
        p.media_mut(id).unwrap().by_ai = [(format!("medium {id}"), ["cut".to_string()].into())].into();
    }
    let p = Arc::new(p);
    let seq = p.seq(q).unwrap();
    let (mut read, mut missing) = (BTreeSet::new(), vec![]);
    for eye in [0, 1, 2] {
        let o = RenderOpts { eye, ..opts(W, H) };
        for n in 0..R.to_frame(seq.duration()) {
            let plan = Plan::build(&p, seq, f(n), &o);
            let mut needs: Vec<Id> = vec![];
            let mut all = |pl: &Plan| needs.extend(pl.needs.iter().map(|x| x.media));
            all(&plan);
            plan.visit(&mut |pl, _| all(pl));
            needs.sort_unstable();
            needs.dedup();
            let said = by_ai::read(&p, seq, (f(n), f(n + 1)), &mut |_, _| {});
            for m in needs.into_iter().filter(|m| *m != 0) {
                read.insert(m);
                if !said.iter().any(|d| d.0 == format!("medium {m}")) {
                    missing.push(format!("frame {n}, eye {eye}: medium {m}"))
                }
            }
        }
    }
    missing.dedup();
    assert!(missing.is_empty(), "pictures read media whose notes are not read there: {missing:#?}");
    assert!(read.contains(&matte) && read.contains(&right) && read.len() >= 4, "the timeline reads {read:?}; the matte is {matte}, the right eye {right}");
}
#[test]
fn the_way_it_is_rendered() {
    let (p, q) = everything();
    let p = Arc::new(p);
    let base = opts(W, H);
    let a = look(&p, q, f(40), &base);
    let mut n = 0;
    let mut differs = |what: &str, o: RenderOpts| {
        let b = look(&p, q, f(40), &o);
        assert!(!wrong(&a, &b), "{what}");
        n += (a.px != b.px) as u32;
    };
    differs("size", RenderOpts { w: 64, h: 36, ..base.clone() });
    differs("draft", RenderOpts { quality: Quality::Draft, ..base.clone() });
    differs("normal", RenderOpts { quality: Quality::Normal, ..base.clone() });
    differs("bypass", RenderOpts { bypass_grades: true, ..base.clone() });
    differs("raw", RenderOpts { raw: true, ..base.clone() });
    differs("proxy", RenderOpts { proxy: true, ..base.clone() });
    differs("transparent", RenderOpts { transparent: true, ..base.clone() });
    differs("no effects", RenderOpts { bypass_fx: true, ..base.clone() });
    differs("no compositions", RenderOpts { bypass_comps: true, ..base.clone() });
    differs("no subtitles", RenderOpts { hide_subtitles: true, ..base.clone() });
    differs("subtitles of another track", RenderOpts { subtitles_of: Some(0), ..base.clone() });
    differs("output", RenderOpts { output: Some("pq".into()), ..base.clone() });
    differs("peak", RenderOpts { peak_nits: Some(400.0), output: Some("pq".into()), ..base.clone() });
    assert!(n >= 8, "{n}");
    // how it is made is not part of what it is
    for o in [RenderOpts { exact: false, ..base.clone() }, RenderOpts { live: true, ..base.clone() }] {
        assert_eq!(look(&p, q, f(40), &o).key.map(|i| i.key), a.key.clone().map(|i| i.key));
    }
    for o in [RenderOpts { only: Some(1), ..base.clone() }, RenderOpts { key: Some((1, 1)), ..base.clone() }] {
        assert_eq!(look(&p, q, f(40), &o).key, Err(Unkeyed::Passing));
    }
}
// ------------------------------------------------------------------ precise
#[test]
fn what_cannot_be_seen_keeps_the_key() {
    let (p, q) = everything();
    let k = key(&p, q, f(40));
    let edit = |what: &str, g: &dyn Fn(&mut Project)| {
        let mut x = p.clone();
        g(&mut x);
        assert_eq!(key(&x, q, f(40)), k, "{what}");
    };
    // effects go on over the borders of a picture of everything around
    let mut round = p.clone();
    round.seq_mut(q).unwrap().sphere = true;
    assert_ne!(key(&round, q, f(40)), k, "everything around");
    edit("names", &|p| {
        p.name = "other".into();
        p.media.values_mut().for_each(|m| Arc::make_mut(m).name = "x".into());
        p.seq_mut(q).unwrap().name = "y".into();
        p.seq_mut(q)
            .unwrap()
            .video
            .iter_mut()
            .for_each(|t| Arc::make_mut(t).clips.iter_mut().for_each(|c| Arc::make_mut(c).name = "z".into()))
    });
    edit("ratings, notes, markers", &|p| {
        p.media.values_mut().for_each(|m| {
            let m = Arc::make_mut(m);
            (m.rating, m.notes, m.label, m.mark_in) = (5, "other".into(), LabelColor::Teal, None)
        });
        p.seq_mut(q).unwrap().markers.push(Marker { id: 9999, t: f(3), ..Default::default() })
    });
    edit("another clip far away", &|p| {
        let id = p.seq(q).unwrap().video[0].clips[2].id;
        let c = p.clip_mut(q, id).unwrap();
        c.speed = 1.0;
        c.grade = None
    });
    edit("a keyframe of another shot of the grade", &|p| {
        let id = p.seq(q).unwrap().video[0].clips[0].id;
        let c = p.clip_mut(q, id).unwrap();
        let g = Arc::make_mut(c.grade.as_mut().unwrap());
        g.nodes[0].label = "renamed".into();
        g.nodes[0].pos = [99.0, 1.0];
    });
    edit("sound", &|p| {
        let id = p.seq(q).unwrap().video[0].clips[0].id;
        let c = p.clip_mut(q, id).unwrap();
        c.audio.set_f(schemas::clip_audio(), "volume", -6.0).unwrap();
        p.seq_mut(q).unwrap().master_muted = true
    });
    // a clip keeps its pictures wherever it goes (nothing in this one counts from the start of the timeline)
    let mut p = Project::default();
    let m = media(&mut p, "a");
    let c = Clip { id: p.new_id(), media: m, dur: f(100), src_in: f(20), fx: vec![effect("film_grain", json!({}))], ..Default::default() };
    let here = timeline(&mut p, vec![vec![c.clone()]]);
    let there = timeline(&mut p, vec![vec![Clip { start: f(777), id: 4242, ..c.clone() }]]);
    assert_eq!(key(&p, here, f(33)), key(&p, there, f(777 + 33)));
    assert_ne!(key(&p, here, f(33)), key(&p, here, f(34)));
    // cut in two, the second part goes on with the same pictures
    let cut = Clip { id: 4243, start: f(30), dur: f(70), src_in: f(50), key_origin: f(30), ..c.clone() };
    let cut = timeline(&mut p, vec![vec![Clip { dur: f(30), ..c }, cut]]);
    assert_eq!(key(&p, here, f(33)), key(&p, cut, f(33)));
    let (a, b) = (look(&Arc::new(p.clone()), here, f(33), &opts(W, H)), look(&Arc::new(p.clone()), cut, f(33), &opts(W, H)));
    assert!(a.px == b.px);
}
#[test]
fn files_are_part_of_it() {
    let dir = std::env::temp_dir().join(format!("pounce-identity-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let lut = dir.join("a.cube");
    let write = |k: f32| {
        std::fs::write(
            &lut,
            format!(
                "LUT_3D_SIZE 2\n{}",
                (0..8).map(|i| format!("{} {} {}\n", (i & 1) as f32 * k, (i >> 1 & 1) as f32 * k, (i >> 2) as f32 * k)).collect::<String>()
            ),
        )
        .unwrap()
    };
    write(1.0);
    let mut p = Project::default();
    let m = media(&mut p, "a");
    let n = Node { id: 1, lut: lut.to_string_lossy().into_owned(), ..Default::default() };
    let g = Grade { nodes: vec![n], output: 1, ..Default::default() };
    let c = Clip { id: p.new_id(), media: m, dur: f(100), grade: Some(Arc::new(g)), ..Default::default() };
    let q = timeline(&mut p, vec![vec![c]]);
    let of = |p: &Project| {
        let p = Arc::new(p.clone());
        Plan::build(&p, p.seq(q).unwrap(), f(1), &opts(W, H)).identity().unwrap()
    };
    let a = of(&p);
    assert!(!a.rested, "seen for the first time: it may have changed a moment ago");
    std::thread::sleep(std::time::Duration::from_millis(3100));
    let b = of(&p);
    assert!(b.rested && b.key == a.key);
    write(0.5);
    std::thread::sleep(std::time::Duration::from_millis(700));
    let c = of(&p);
    assert!(!c.rested && c.key != a.key);
    std::fs::remove_file(&lut).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(700));
    assert!(![a.key, c.key].contains(&of(&p).key));
    let _ = std::fs::remove_dir_all(&dir);
    // an image sequence changes file by file: it is named by the file of the picture that is seen (`a_run_of_pictures_is_its_files`), here the only one
    Arc::make_mut(p.media.get_mut(&m).unwrap()).info.container = "image_sequence".into();
    let p = Arc::new(p);
    assert!(Plan::build(&p, p.seq(q).unwrap(), f(1), &opts(W, H)).identity().is_ok());
}
/// A film of a sensor (CinemaDNG) can be kept: the identity holds the file of the frame that is seen, and no other one.
#[test]
fn a_film_of_a_sensor_is_its_files() {
    let dir = std::env::temp_dir().join(format!("pounce-identity-film-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |k: u32| dir.join(format!("A001_{k:06}.dng"));
    (0..100).for_each(|k| std::fs::write(file(k), format!("frame {k}")).unwrap());
    let mut p = Project::default();
    let m = media(&mut p, "a");
    {
        let x = Arc::make_mut(p.media.get_mut(&m).unwrap());
        x.path = file(0).to_string_lossy().into_owned();
        x.info.container = "image_sequence".into();
        x.info.meta.insert("sequence.first".into(), "0".into());
        let v = &mut x.info.video[0];
        (v.codec, v.raw, v.frames) = ("cinemadng".into(), true, 100);
    }
    let c = Clip { id: p.new_id(), media: m, dur: f(50), ..Default::default() };
    let q = timeline(&mut p, vec![vec![c]]);
    let p = Arc::new(p);
    let of = |n: i64| Plan::build(&p, p.seq(q).unwrap(), f(n), &opts(W, H)).identity().unwrap().key;
    let (a, b) = (of(10), of(20));
    assert_ne!(a, b);
    assert_eq!(of(10), a);
    let rate = p.media[&m].info.video[0].rate;
    let shown = rate.to_frame(f(10)) as u32;
    std::fs::write(file(shown), "another frame").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(700));
    assert_ne!(of(10), a, "its file is another one");
    assert_eq!(of(20), b, "that of the other frame is not");
    // one that went: the one before it stands in
    std::fs::remove_file(file(rate.to_frame(f(20)) as u32)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1300));
    assert_ne!(of(20), b);
    let _ = std::fs::remove_dir_all(&dir);
}
/// A run of pictures of any kind (a time-lapse of photos, plates of effects) is kept as a film of a sensor is: by the file of the picture that is seen (feedback
/// of 0.18.0: "cache op=render fails for image-sequence clips").
#[test]
fn a_run_of_pictures_is_its_files() {
    let dir = std::env::temp_dir().join(format!("pounce-identity-run-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |k: u32| dir.join(format!("tl_{k:04}.png"));
    (0..60).for_each(|k| std::fs::write(file(k), format!("picture {k}")).unwrap());
    let mut p = Project::default();
    let m = media(&mut p, "a");
    {
        let x = Arc::make_mut(p.media.get_mut(&m).unwrap());
        x.path = file(0).to_string_lossy().into_owned();
        x.info.container = "image_sequence".into();
        x.info.meta.insert("sequence.first".into(), "0".into());
        let v = &mut x.info.video[0];
        (v.codec, v.raw, v.frames) = ("png".into(), false, 60);
    }
    let c = Clip { id: p.new_id(), media: m, dur: f(50), ..Default::default() };
    let q = timeline(&mut p, vec![vec![c]]);
    let p = Arc::new(p);
    let of = |n: i64| Plan::build(&p, p.seq(q).unwrap(), f(n), &opts(W, H)).identity().map(|i| i.key);
    let (a, b) = (of(10).expect("a picture of a run has an identity"), of(20).unwrap());
    assert_ne!(a, b);
    let rate = p.media[&m].info.video[0].rate;
    std::fs::write(file(rate.to_frame(f(10)) as u32), "painted over").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(700));
    assert_ne!(of(10).unwrap(), a, "its file is another one");
    assert_eq!(of(20).unwrap(), b, "that of the other picture is not");
    let _ = std::fs::remove_dir_all(&dir);
}
/// What a clip of everything around is drawn with besides its own values (steady.rs): whether its timeline is of the half in front (VR180), whether the
/// timeline that a compound clip shows is, and which eye is drawn. Each is another picture, so another key: a kept picture is never shown for it.
#[test]
fn what_everything_around_is_drawn_with() {
    let s = schemas::clip_video();
    let mut p = Project::default();
    let m = media(&mut p, "around");
    // both eyes beside each other, as its file says
    Arc::make_mut(p.media.get_mut(&m).unwrap()).info.video[0].projection = "equirect eyes=left_right".into();
    // everything around, turned
    let turned = |mut c: Clip| {
        c.video.set_f(s, "sphere", 2.0).unwrap();
        c.video.set_f(s, "look_yaw", 40.0).unwrap();
        c.video.set_f(s, "look_pitch", 10.0).unwrap();
        c
    };
    let c = turned(Clip { id: p.new_id(), media: m, dur: f(100), ..Default::default() });
    let q = timeline(&mut p, vec![vec![c]]);
    // (a timeline of VR180 is as wide as high)
    let square = |p: &mut Project, q: Id, vr180: bool| {
        let x = p.seq_mut(q).unwrap();
        (x.width, x.height, x.sphere, x.vr180) = (H, H, true, vr180);
    };
    square(&mut p, q, false);
    p.seq_mut(q).unwrap().stereo = true;
    // a compound clip of a timeline of the same recording, and the same of one of VR180
    let inner = |p: &mut Project, vr180: bool| {
        let c = Clip { id: p.new_id(), media: m, dur: f(100), ..Default::default() };
        let q = timeline(p, vec![vec![c]]);
        square(p, q, vr180);
        q
    };
    let (flat, half) = (inner(&mut p, false), inner(&mut p, true));
    let nest = turned(Clip { id: p.new_id(), kind: ClipKind::Compound, sequence: flat, dur: f(100), ..Default::default() });
    let (nest, outer) = (nest.id, timeline(&mut p, vec![vec![nest]]));
    square(&mut p, outer, false);
    let o = opts(H, H);
    let at = |p: &Project, q: Id, eye: u8| look(&Arc::new(p.clone()), q, f(30), &RenderOpts { eye, ..o.clone() });
    let mut bad = vec![];
    let mut differs = |what: &str, a: &Seen, b: &Seen| {
        if a.px.is_empty() || a.px == b.px {
            bad.push(format!("{what}: the same picture, it shows nothing"))
        }
        if a.key.as_ref().map(|i| i.key) == b.key.as_ref().map(|i| i.key) {
            bad.push(format!("{what}: another picture under the same key"))
        }
    };
    // the same project is the same picture under the same key
    for (q, eye) in [(q, 1), (outer, 0)] {
        let (a, b) = (at(&p, q, eye), at(&p, q, eye));
        assert!(a.px == b.px && a.key.as_ref().ok().map(|i| i.key) == b.key.as_ref().ok().map(|i| i.key) && a.key.is_ok(), "{q} {eye}");
    }
    // its own timeline of the half in front
    let mut x = p.clone();
    square(&mut x, q, true);
    differs("timeline of VR180", &at(&p, q, 1), &at(&x, q, 1));
    // the other eye, and the eyes swapped
    differs("right eye", &at(&p, q, 1), &at(&p, q, 2));
    let mut x = p.clone();
    x.clip_mut(q, p.seq(q).unwrap().video[0].clips[0].id).unwrap().video.set_f(s, "swap_eyes", 1.0).unwrap();
    differs("eyes swapped", &at(&p, q, 1), &at(&x, q, 1));
    // the timeline inside: another one, of VR180; the same one, made one of VR180
    let mut x = p.clone();
    x.clip_mut(outer, nest).unwrap().sequence = half;
    differs("a compound clip of a timeline of VR180", &at(&p, outer, 0), &at(&x, outer, 0));
    let mut x = p.clone();
    square(&mut x, flat, true);
    differs("the timeline inside made one of VR180", &at(&p, outer, 0), &at(&x, outer, 0));
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What drawing code reads of a project, a timeline, a clip and a media item: reading something that the key leaves out, beyond the plan that
/// evaluates it, has to be decided here.
#[test]
fn nothing_else_is_read() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut files = vec![];
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out)
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p)
            }
        }
    }
    walk(std::path::Path::new(root), &mut files);
    let of = |s: &str, what: &str| -> Vec<String> {
        s.match_indices(what)
            .map(|(i, _)| s[i + what.len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect::<String>())
            .filter(|x| !x.is_empty())
            .collect()
    };
    let mut bad = vec![];
    for p in files {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        // the plan evaluates, and comp/build.rs for it (into what CompPlan::write says); identity.rs decides; scopes and the viewer show what is there
        // (more.rs and space.rs are parts of build.rs)
        if ["plan.rs", "build.rs", "more.rs", "space.rs", "identity.rs", "groups.rs", "titles_place.rs"].contains(&name.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        let text = text.split("#[cfg(test)]").next().unwrap();
        for x in of(text, "project.") {
            // the light of a composition is found when it is planned, and part of what it writes
            let light = (name.as_str(), x.as_str()) == ("mod.rs", "media");
            // the same layers as on an SDR timeline, a plan of its own that says of the project what this one does (`painted_tones_on_hdr_outputs`)
            let sdr = (name.as_str(), x.as_str()) == ("paint.rs", "clone");
            // which helper of a plug-in draws it: a place to find that
            // (and whose noise was measured in the whole photo: what is drawn by it is a part alone, which has no name)
            let helper = matches!((name.as_str(), x.as_str()), ("ofx.rs" | "nr.rs", "uuid"));
            // which frame of a recording or a timeline stands behind a repaired one: what they are is in the identity by the frames that are read of them
            let behind = name == "flow_nodes.rs" && (x == "media" || x == "seq");
            if x != "color" && !light && !sdr && !helper && !behind {
                bad.push(format!("{name}: project.{x}"))
            }
        }
        for x in of(text, "plan.seq.") {
            // (how a picture is scaled: of the timeline and the clip, both part of the key; whether the timeline is of everything around or of the
            // half in front of it, written with its size: `what_everything_around_is_drawn_with`)
            // what a plug-in of OpenFX is told of the length of what it is on is part of the key (`ofx::span`)
            let span = name == "ofx.rs" && ["id", "video", "duration"].contains(&x.as_str());
            if !["rate", "width", "height", "scaling_of", "sphere", "vr180"].contains(&x.as_str()) && !span {
                bad.push(format!("{name}: plan.seq.{x}"))
            }
        }
        for x in of(text, "clip.") {
            let ok = ["video", "fx", "stream", "kind", "generator", "gen_params", "stabilization", "retime", "flow", "map", "local_time", "by_frame", "way"];
            // titles and generators: the span is part of the key; transitions begin their flicker with the id of a clip; who asks for an automatic
            // value looks for the clip in a plan of its own, drawing does not
            let place = matches!(
                (name.as_str(), x.as_str()),
                ("titles.rs", "life_run" | "words") | ("generators.rs", "life_run") | ("compose.rs" | "layer.rs" | "automatic.rs", "id")
                    // where a picture of a clip lies is asked of a plan of its own, in which that clip is looked for: nothing is drawn
                    | ("lies.rs", "id")
                    // whose pictures of nodes are kept: a place to find them, not what is drawn
                    | ("node_cache.rs" | "nr.rs", "id")
                    // which helper draws it: a place to find that, not what is drawn
                    | ("ofx.rs", "id")
                    // how long what it is on is, part of the key (`ofx::span`)
                    | ("ofx.rs", "dur" | "key_origin")
                    // which clip is nothing but its recording (told to the export; nothing is drawn)
                    | ("recorded.rs", "id")
                    // whose layer it is among those of the plan, and the clip with one of its effects at full strength
                    | ("paint.rs", "id" | "clone")
                    // HTML graphics: the span, as of generators; the name says which one could not be drawn, in a warning, and is not drawn
                    | ("html.rs", "life_run" | "name")
            );
            if !ok.contains(&x.as_str()) && !place {
                bad.push(format!("{name}: clip.{x}"))
            }
        }
        for x in of(text, "std::env::").into_iter().chain(of(text, "env::var")) {
            if !(name == "ctx.rs" || name == "files.rs" || x == "temp_dir") {
                bad.push(format!("{name}: environment {x}"))
            }
        }
    }
    assert!(bad.is_empty(), "read by drawing code and not part of the identity of pictures: {bad:#?}");
}
#[test]
fn what_it_costs_to_know() {
    let (p, q) = everything();
    let p = Arc::new(p);
    let seq = p.seq(q).unwrap().clone();
    let o = opts(3840, 2160);
    let n = 400;
    let mut plans: Vec<Plan> = vec![];
    let t = std::time::Instant::now();
    (0..n).for_each(|i| plans.push(Plan::build(&p, &seq, f(i % 260), &o)));
    let build = t.elapsed().as_secs_f64() / n as f64;
    plans.iter().for_each(|p| assert!(p.identity().is_ok()));
    let t = std::time::Instant::now();
    plans.iter().for_each(|p| assert!(p.identity().is_ok()));
    let id = t.elapsed().as_secs_f64() / n as f64;
    eprintln!("a plan {:.1} us, its identity {:.1} us", build * 1e6, id * 1e6);
    assert!(id < 0.5e-3, "{id}");
}
/// Axes that have keyframes of their own (key-curves): another time, value or way of one of them is another picture and another key; what is far from the moment, on every
/// axis, leaves the key alone.
#[test]
fn every_keyframe_of_an_axis() {
    let mut p = Project::default();
    let m = media(&mut p, "axes");
    let mut c = Clip { id: 5, kind: ClipKind::Media, media: m, dur: f(100), ..Default::default() };
    let s = schemas::clip_video();
    let ks = [(0, [-20.0, 4.0]), (20, [12.0, -9.0]), (40, [30.0, 10.0]), (70, [0.0, 0.0]), (95, [9.0, 9.0])];
    c.video.set_keys(s, "position", ks.iter().map(|(n, v)| Keyframe::vec(f(*n), [v[0], v[1], 0.0, 0.0])).collect()).unwrap();
    c.video.separate(s, "position").unwrap();
    let q = timeline(&mut p, vec![vec![c]]);
    let o = opts(W, H);
    let at = |p: &Project, n: i64| look(&Arc::new(p.clone()), q, f(n), &o);
    let edit = |axis: &str, g: &dyn Fn(&mut ParamSet, &'static ParamSchema, &str)| {
        let mut n = p.clone();
        let (i, k) = pn_model::params::axis_of(s, axis).unwrap();
        let c = n.clip_mut(q, 5).unwrap();
        let (mut one, table) = c.video.axis(s, i, k).unwrap();
        g(&mut one, table, axis);
        c.video.put_axis(s, i, k, &one).unwrap();
        n
    };
    let before = at(&p, 30);
    let before_key = before.key.as_ref().unwrap().key;
    let mut other = 0;
    for axis in ["position_x", "position_y"] {
        let near: [&dyn Fn(&mut ParamSet, &'static ParamSchema, &str); 4] = [
            &|one, t, a| one.add_key(t, a, Keyframe::new(f(20), 25.0)).unwrap(),
            &|one, t, a| one.add_key(t, a, Keyframe::new(f(33), -20.0)).unwrap(),
            &|one, t, a| {
                let mut k = one.keys(a).unwrap().to_vec();
                k[1] = k[1].with(Interp::Hold);
                one.set_keys(t, a, k).unwrap()
            },
            &|one, _, a| assert!(one.remove_key(a, f(40), Time(1))),
        ];
        for g in near {
            let n = edit(axis, g);
            let after = at(&n, 30);
            assert!(!wrong(&before, &after), "{axis}: another picture under the same key");
            assert_ne!(after.key.as_ref().unwrap().key, before_key, "{axis}");
            other += (after.px != before.px) as u32;
        }
        // far from it
        let n = edit(axis, &|one, t, a| one.add_key(t, a, Keyframe::new(f(95), 1.0)).unwrap());
        assert_eq!(at(&n, 30).key.unwrap().key, before_key, "{axis}: far away");
    }
    assert_eq!(other, 8, "each is seen");
}
