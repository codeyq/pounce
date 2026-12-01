//! Every grading tool against its formula  9.4), computed by tools/qa/grade_reference.py, which has no code of Pounce:
//! a chart of integer Y'CbCr codes goes in, node codes come out. The script refuses cases whose chart cannot tell a tool from its faults.
use pn_base::*;
use pn_gpu::*;
use pn_media::*;
use pn_model::schemas;
use pn_model::*;
use pn_render::*;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

#[derive(serde::Deserialize)]
struct Reference {
    tolerance: f64,
    /// 10 bit Y'CbCr, full range.
    codes: Vec<[u16; 3]>,
    keys: Vec<Key>,
    cases: Vec<Case>,
}
/// Values of a qualifier and what it lets through of each patch.
#[derive(serde::Deserialize)]
struct Key {
    name: String,
    /// Of the chart and of the nodes.
    space: String,
    values: Map<String, Value>,
    want: Vec<f64>,
}
#[derive(serde::Deserialize)]
struct Case {
    name: String,
    source: String,
    working: String,
    values: Map<String, Value>,
    /// Points of the tone curves by channel, of the hue curves by name.
    curves: BTreeMap<String, Vec<[f32; 2]>>,
    /// "corrector" or "transform".
    kind: NodeType,
    /// None: a patch that the formula says nothing about.
    want: Vec<Option<[f64; 3]>>,
}
impl Case {
    fn node(&self, n: &mut Node) {
        n.kind = self.kind;
        for (k, v) in &self.values {
            n.params.set_json(n.schema(), k, v, None).unwrap()
        }
        for (k, v) in &self.curves {
            let c = &mut n.curves;
            *match k.as_str() {
                "y" => &mut c.y,
                "r" => &mut c.r,
                "g" => &mut c.g,
                "b" => &mut c.b,
                "hue_hue" => &mut c.hue_hue,
                "hue_sat" => &mut c.hue_sat,
                "hue_lum" => &mut c.hue_lum,
                "lum_sat" => &mut c.lum_sat,
                "sat_sat" => &mut c.sat_sat,
                "sat_lum" => &mut c.sat_lum,
                k => panic!("{k}"),
            } = v.clone()
        }
    }
}
fn reference() -> &'static Reference {
    static R: OnceLock<Reference> = OnceLock::new();
    R.get_or_init(|| serde_json::from_str(include_str!("reference/grade.json")).unwrap())
}
/// 16×16 patches of 8×8 px. `full`: the levels that the file says it has.
fn frame(codes: &[[u16; 3]], full: bool) -> FrameRef {
    let (w, h) = (128usize, 128usize);
    let mut pb = PixelBuffer::new(w as u32, h as u32, fourcc(if full { b"xf44" } else { b"x444" })).unwrap();
    let at = |x: usize, y: usize| codes.get(y / 8 * 16 + x / 8).unwrap_or(&[0, 512, 512]).map(|v| v << 6);
    for plane in 0..2 {
        pb.map_write(plane, |d, bpr| {
            for y in 0..h {
                for x in 0..w {
                    let c = at(x, y);
                    match plane {
                        0 => d[y * bpr + x * 2..][..2].copy_from_slice(&c[0].to_le_bytes()),
                        _ => {
                            d[y * bpr + x * 4..][..2].copy_from_slice(&c[1].to_le_bytes());
                            d[y * bpr + x * 4 + 2..][..2].copy_from_slice(&c[2].to_le_bytes())
                        }
                    }
                }
            }
        })
        .unwrap()
    }
    let pb = pb.freeze();
    let planes = (0..2).map(|i| pb.texture(i, PixelBuffer::plane_format(pb.format(), i).unwrap()).unwrap()).collect();
    Arc::new(VideoFrame {
        pb,
        index: 0,
        pts: Time::ZERO,
        dur: Time::SECOND,
        crop: [0.0, 0.0, 128.0, 128.0],
        layout: Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 10 },
        color: FrameColor { matrix: 1, full_range: full, ..Default::default() },
        planes,
        concealed: false,
    })
}
/// The chart through one clip: codes of the working space, as 32-bit floats. `full`: what the file says; `levels`: what somebody said.
fn render(
    codes: &[[u16; 3]],
    (source, working): (&str, &str),
    node: impl Fn(&mut Node),
    full: bool,
    levels: Option<bool>,
    key: bool,
) -> Vec<[f64; 3]> {
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = (working.into(), working.into(), "none".into());
    let video = VideoStream {
        width: 128,
        height: 128,
        coded_w: 128,
        coded_h: 128,
        par: 1.0,
        rate: FrameRate::new(60, 1),
        frames: 600,
        duration: Time::SECOND * 10,
        bit_depth: 10,
        chroma: 444,
        ..Default::default()
    };
    let info =
        MediaInfo { video: vec![video], duration: Time::SECOND * 10, color_space: source.into(), range_hint: -1, ..Default::default() };
    let media = p.add_media(MediaItem { name: "m".into(), path: "/synthetic".into(), info, range_override: levels, ..Default::default() });
    let mut g = pn_model::edit::default_grade(&mut p);
    node(&mut g.nodes[0]);
    let clip = Clip { id: p.new_id(), media, dur: Time::SECOND, grade: Some(Arc::new(g)), ..Default::default() };
    let track = Track { id: p.new_id(), clips: vec![Arc::new(clip)], ..Default::default() };
    let sid = p.add_sequence(Sequence {
        width: 128,
        height: 128,
        rate: FrameRate::new(60, 1),
        video: vec![Arc::new(track)],
        ..Default::default()
    });
    let p = Arc::new(p);
    let c = &p.seq(sid).unwrap().video[0].clips[0];
    let key = key.then(|| (c.id, c.grade.as_ref().unwrap().nodes[0].id));
    let opts = RenderOpts { quality: Quality::High, exact: true, key, ..RenderOpts::new(128, 128) };
    let plan = Plan::build(&p, p.seq(sid).unwrap(), Time::ZERO, &opts);
    let (f, q) = (frame(codes, full), &gpu().main);
    let target = q.texture(128, 128, fmt::RGBA32F);
    let mut cmd = q.cmd("chart");
    let info = Renderer::global().render(&mut cmd, &plan, &move |_: &Need| Some(f.clone()), &target, q).unwrap();
    cmd.commit().wait().unwrap();
    assert!(info.complete && info.warnings.is_empty(), "{:?}", info.warnings);
    let img = read_image(q, &target, working).unwrap();
    (0..codes.len()).map(|k| img.px[(k / 16 * 8 + 4) * 128 + k % 16 * 8 + 4]).map(|p| [0, 1, 2].map(|c| p[c] as f64)).collect()
}
/// All cases of a tool. A tool without cases is a mistake here.
fn check(tool: &str) {
    let r = reference();
    let of = |c: &&Case| c.name.strip_prefix(tool).is_some_and(|x| x.starts_with('.'));
    let mut bad = vec![];
    let mut n = 0;
    for c in r.cases.iter().filter(of) {
        n += 1;
        let got = render(&r.codes, (&c.source, &c.working), |n| c.node(n), true, None, false);
        let worst = got
            .iter()
            .zip(&c.want)
            .enumerate()
            .filter_map(|(k, (g, w))| Some((k, g, w.as_ref()?)))
            .map(|(k, g, w)| ((0..3).map(|i| (g[i] - w[i]).abs()).fold(0.0, f64::max), k))
            .fold((0.0, 0), |m, x| if x.0 > m.0 { x } else { m });
        println!("{:<44} largest difference {:.6}", c.name, worst.0);
        // (HDR zones are read from a table of 1024 places over 40 stops)
        let tolerance = if tool == "zones" { 5.0 * r.tolerance } else { r.tolerance };
        if worst.0.is_nan() || worst.0 > tolerance {
            let k = worst.1;
            bad.push(format!("{}: patch {k} ({:?}) is {:.5?}, the formula gives {:.5?}", c.name, r.codes[k], got[k], c.want[k]))
        }
        // greys stay grey through everything that treats the channels alike
        let alike = c.kind == NodeType::Corrector
            && !["lift.", "gamma.", "gain.", "offset.", "primaries.", "node_space.", "temp.", "tint.", "white.", "lum_mix.", "curves.", "log."]
                .iter()
                .any(|p| c.name.starts_with(p));
        if alike {
            for g in &got[..32] {
                let d = g.iter().fold(0.0, |m: f64, v| m.max((v - g[1]).abs()));
                if d > tolerance {
                    bad.push(format!("{}: a grey becomes {g:.5?}", c.name));
                    break;
                }
            }
        }
    }
    assert!(n > 0, "no case for {tool}");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
macro_rules! tools { ($($(#[$m:meta])* $name:ident => $($tool:literal),+;)*) => { $($(#[$m])* #[test] fn $name() { $(check($tool);)+ })* } }
tools! {
    lift => "lift";
    gamma => "gamma";
    gain => "gain";
    offset => "offset";
    primaries_stand_in_their_order => "primaries";
    luma_mix => "lum_mix";
    nodes_work_in_the_working_space => "node_space";
    exposure_is_stops_of_light => "exposure";
    temperature => "temp";
    tint => "tint";
    the_white_balance_of_aces => "white";
    contrast => "contrast";
    pivot => "pivot";
    saturation => "saturation";
    hue => "hue";
    shadows => "shadows";
    highlights => "highlights";
    shadows_and_highlights_together => "recovery";
    vibrance => "vibrance";
    curves => "curves";
    hue_curves => "hue_curves";
    /// cm-working-space: limits of tone lie where the light is, in every log.
    soft_clip => "soft_clip";
    log_wheels => "log";
    hdr_zones => "zones";
    transform_nodes => "transform";
}
/// What qualifiers let through, as the key of the node is shown: HSL, RGB and luma, limits, softness on both sides, hue around red, inverted, cleaned,
/// with gain and offset. A key is read from the picture of half floats.
#[test]
fn qualifiers_let_through_what_the_formulas_say() {
    let r = reference();
    let mut bad = vec![];
    assert_eq!(r.keys.len(), 15);
    for k in &r.keys {
        let set = |n: &mut Node| k.values.iter().for_each(|(id, v)| n.params.set_json(schemas::node(), id, v, None).unwrap());
        let got = render(&r.codes, (&k.space, &k.space), set, true, None, true);
        let (worst, i) = got
            .iter()
            .zip(&k.want)
            .enumerate()
            .map(|(i, (g, w))| ((g[0] - w).abs(), i))
            .fold((0.0, 0), |m, x| if x.0 > m.0 { x } else { m });
        println!("{:<16} {worst:.6}", k.name);
        if worst > 1e-3 || worst.is_nan() {
            bad.push(format!("{}: patch {i} {:?} has {:.4}, the formula gives {:.4}", k.name, r.codes[i], got[i][0], k.want[i]))
        }
        assert!(got.iter().all(|g| g[0] == g[1] && g[1] == g[2]), "{}: a key is grey", k.name);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Levels: what the file says, unless somebody says otherwise; the codes as BT.709 turns them into R'G'B' (section 10).
#[test]
fn levels_are_those_that_were_said() {
    let r = reference();
    let rgb = |c: &[u16; 3], full: bool| {
        let [y, b, r] = c.map(|v| v as f64);
        let (y, cb, cr) = if full {
            (y / 1023.0, (b - 512.0) / 1023.0, (r - 512.0) / 1023.0)
        } else {
            ((y - 64.0) / 876.0, (b - 512.0) / 896.0, (r - 512.0) / 896.0)
        };
        let (red, blue) = (y + 1.5748 * cr, y + 1.8556 * cb);
        [red, (y - 0.2126 * red - 0.0722 * blue) / 0.7152, blue]
    };
    for file in [true, false] {
        for said in [None, Some(false), Some(true)] {
            let got = render(&r.codes, ("davinci-intermediate", "davinci-intermediate"), |_| (), file, said, false);
            for (g, c) in got.iter().zip(&r.codes) {
                let want = rgb(c, said.unwrap_or(file));
                assert!(
                    (0..3).all(|k| (g[k] - want[k]).abs() < r.tolerance),
                    "file {file}, said {said:?}: {c:?} is {g:.4?}, want {want:.4?}"
                )
            }
        }
    }
}
/// Every case of the file belongs to a test above.
#[test]
fn no_case_is_left_out() {
    let source = include_str!("grade_reference.rs");
    for c in &reference().cases {
        let tool = c.name.split('.').next().unwrap();
        assert!(source.contains(&format!("=> \"{tool}\"")) || source.contains(&format!(", \"{tool}\"")), "{}", c.name)
    }
}
