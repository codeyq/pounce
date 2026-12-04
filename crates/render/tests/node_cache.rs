//! color-nodes: "node-cached rendering". While a frame stands still, what the nodes before an edited one made is not made again, and the picture is, bit
//! for bit, the one that is made from nothing; what did change is made. A frame that is seen once keeps nothing.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, MutexGuard};

const W: u32 = 256;
const H: u32 = 144;
/// One after the other: what is kept is kept for all of them.
fn turn() -> MutexGuard<'static, ()> {
    static T: Mutex<()> = Mutex::new(());
    T.lock().unwrap_or_else(|e| e.into_inner())
}
fn grade(nodes: &[Value]) -> Grade {
    let mut g = Grade::default();
    for (i, v) in nodes.iter().enumerate() {
        let id = i as Id + 1;
        let mut n = Node { id, inputs: vec![i as Id], ..Default::default() };
        if let Some(k) = v["fx"].as_str() {
            (n.kind, n.fx) = (NodeType::Fx, k.into());
        }
        let s = n.schema();
        for (k, x) in v.as_object().unwrap().iter().filter(|x| x.0 != "fx") {
            n.params.set_json(s, k, x, None).unwrap_or_else(|e| panic!("{k}: {e:#}"));
        }
        g.output = id;
        g.nodes.push(n);
    }
    g
}
struct Show {
    s: Setup,
    f: Arc<pn_media::VideoFrame>,
}
impl Show {
    fn new() -> Show {
        let mut s = Setup::space(W, H, "rec709");
        s.p.next_id += 10;
        Show { s, f: scene_frame(Scene::Portrait, W as usize, H as usize) }
    }
    fn at(&self, g: &Grade, t: Time, o: &RenderOpts) -> (Vec<[f32; 4]>, RenderInfo) {
        let mut s = Setup { p: self.s.p.clone(), clip: self.s.clip.clone(), ..Setup::space(W, H, "rec709") };
        s.clip.grade = Some(Arc::new(g.clone()));
        let (p, q) = s.build();
        let f = self.f.clone();
        let plan = Plan::build(&p, &q, t, o);
        let (i, info) = render_image(&pn_gpu::gpu().background, &plan, &move |_: &Need| Some(f.clone())).unwrap();
        (i.px, info)
    }
    fn show(&self, g: &Grade) -> (Vec<[f32; 4]>, RenderInfo) {
        self.at(g, Time::SECOND, &opts(W, H))
    }
    /// The same picture from nothing.
    fn fresh(&self, g: &Grade) -> (Vec<[f32; 4]>, RenderInfo) {
        Renderer::forget_nodes();
        self.show(g)
    }
}
fn heavy() -> Vec<Value> {
    vec![
        json!({"exposure": 0.3, "nr_luma": 40, "nr_chroma": 40}),
        json!({"fx": "gaussian_blur", "radius": 30.0}),
        json!({"qual_on": true, "qual_mode": "luma", "qual_lum": [0.3, 1.0, 0.1, 0.0], "qual_clean": [20, 0.1, 0.9, 6], "saturation": 1.4}),
        json!({"contrast": 1.1, "offset": [0.0, 0.0, 0.0, 0.01]}),
    ]
}
#[test]
fn what_stands_before_an_edit_is_not_made_again() {
    let _t = turn();
    let sh = Show::new();
    let mut n = heavy();
    // seen once, nothing is kept; the second time it stands still
    let (first, one) = sh.fresh(&grade(&n));
    assert_eq!(one.kept, 0);
    let (_, two) = sh.show(&grade(&n));
    assert_eq!((two.kept, two.passes), (0, one.passes), "there was nothing kept");
    // the last node is turned: what the three before it made is there
    for e in [0.02, 0.04, 0.06] {
        n[3]["offset"] = json!([0.0, 0.0, 0.0, e]);
        let (px, info) = sh.show(&grade(&n));
        assert!(info.kept >= 3 && info.passes < one.passes, "{e}: {} kept, {} passes of {}", info.kept, info.passes, one.passes);
        assert!(px != first, "the edit is seen");
        assert!(px == sh.fresh(&grade(&n)).0, "{e}: as from nothing");
        // (and it is kept again)
        sh.show(&grade(&n));
        sh.show(&grade(&n));
    }
    // the node in the middle: the noise reduction before it stays, what comes after is made
    let before = sh.show(&grade(&n)).1.kept;
    n[1]["radius"] = json!(12.0);
    let (px, info) = sh.show(&grade(&n));
    assert!(info.kept >= 1 && info.kept < before, "{} of {before}", info.kept);
    assert!(px == sh.fresh(&grade(&n)).0, "the blur that was changed");
    // the first one: nothing of it is of use
    sh.show(&grade(&n));
    sh.show(&grade(&n));
    // (its noise reduction looks at what comes in, the exposure comes after it)
    n[0]["exposure"] = json!(0.5);
    let (px, info) = sh.show(&grade(&n));
    assert_eq!(info.kept, 1, "the noise reduction alone");
    assert!(px == sh.fresh(&grade(&n)).0);
    sh.show(&grade(&n));
    sh.show(&grade(&n));
    n[0]["nr_luma"] = json!(55);
    let (px, info) = sh.show(&grade(&n));
    assert_eq!(info.kept, 0, "everything comes after it");
    assert!(px == sh.fresh(&grade(&n)).0);
}
/// Everything that decides a picture decides whether one that was kept is taken.
#[test]
fn another_moment_frame_size_or_layout_is_another_picture() {
    let _t = turn();
    Renderer::forget_nodes();
    let mut sh = Show::new();
    let g = grade(&heavy());
    let warm = |sh: &Show| {
        sh.show(&g);
        sh.show(&g);
        assert!(sh.show(&g).1.kept >= 3);
    };
    warm(&sh);
    assert_eq!(sh.at(&g, Time::SECOND * 2, &opts(W, H)).1.kept, 0, "another moment");
    assert_eq!(sh.at(&g, Time::SECOND, &opts(W / 2, H / 2)).1.kept, 0, "another size");
    let o = opts(W, H);
    let other = if o.quality == Quality::High { Quality::Normal } else { Quality::High };
    assert_eq!(sh.at(&g, Time::SECOND, &RenderOpts { quality: other, ..o }).1.kept, 0, "another quality");
    // the clip is moved
    let was = sh.s.clip.clone();
    sh.s.clip.video.set(schemas::clip_video(), "position", [40.0, 0.0, 0.0, 0.0], None).unwrap();
    let (moved, info) = sh.show(&g);
    assert_eq!(info.kept, 0, "moved");
    assert!(moved == sh.fresh(&g).0);
    sh.s.clip = was;
    warm(&sh);
    // the recording is read otherwise
    let id = *sh.s.p.media.keys().next().unwrap();
    sh.s.p.media_mut(id).unwrap().exposure = 0.5;
    assert_eq!(sh.show(&g).1.kept, 0, "read otherwise");
    sh.s.p.media_mut(id).unwrap().exposure = 0.0;
    warm(&sh);
    // another frame of the same file
    sh.f = frame_rgba(&Pic::from_fn(W as usize, H as usize, |u, v, _, _| [u, v, 0.4, 1.0]));
    assert_eq!(sh.show(&g).1.kept, 0, "another frame");
    // the working space
    warm(&sh);
    sh.s.p.color.working = "acescct".into();
    assert_eq!(sh.show(&g).1.kept, 0, "another working space");
}
/// Random edits of a graph, each shown with what is kept and from nothing: never another picture.
#[test]
fn kept_pictures_are_never_seen_where_they_do_not_belong() {
    let _t = turn();
    Renderer::forget_nodes();
    let sh = Show::new();
    let mut s = 99u64;
    let mut rnd = move |n: usize| {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((s >> 33) % n as u64) as usize
    };
    let mut n = heavy();
    let (mut kept, mut shown) = (0, 0);
    for step in 0..120 {
        let i = rnd(n.len());
        match rnd(7) {
            0 => n[i]["exposure"] = if n[i]["fx"].is_null() { json!(rnd(9) as f32 * 0.1) } else { continue },
            1 => n[i]["contrast"] = if n[i]["fx"].is_null() { json!(0.9 + rnd(5) as f32 * 0.1) } else { continue },
            2 => n[1]["radius"] = json!(4.0 + rnd(6) as f32 * 8.0),
            3 => n[2]["qual_clean"] = json!([rnd(40), 0.1, 0.9, rnd(12)]),
            4 => n[0]["nr_luma"] = json!(20 + rnd(50)),
            5 => n[3]["offset"] = json!([0.0, 0.0, 0.0, rnd(20) as f32 * 0.002]),
            _ => n.swap(2, 3),
        }
        if n[3]["fx"].is_string() || n[0]["fx"].is_string() || !n[1]["fx"].is_string() {
            n = heavy();
        }
        // sometimes with the old pictures, shown a few times as a hand that rests does
        for _ in 0..rnd(4) {
            sh.show(&grade(&n));
        }
        let (a, info) = sh.show(&grade(&n));
        kept += info.kept;
        shown += 1;
        // (from nothing without throwing away what is kept: another clip of the same frame)
        let clip = Clip { id: 7000 + step, ..sh.s.clip.clone() };
        let own = Show { s: Setup { p: sh.s.p.clone(), clip, ..Setup::space(W, H, "rec709") }, f: sh.f.clone() };
        let (b, fresh) = own.show(&grade(&n));
        assert_eq!(fresh.kept, 0);
        assert!(a == b, "step {step}: {n:?}");
    }
    assert!(kept > 60, "{kept} kept in {shown}");
}
/// A node of a plug-in is another one when that was changed: what was kept of it, and of what comes behind it, is not taken.
#[test]
fn a_plug_in_that_was_changed_is_made_anew() {
    let _t = turn();
    Renderer::forget_nodes();
    let sh = Show::new();
    let plug = |v: &str| {
        let m = json!({"pounce_plugin": 1, "id": "cache.node", "version": "1.0.0", "kind": "effect", "name": {"en": "Node", "zh": "节点"}});
        let k = format!("float4 shade(Pixel at, Params p, Picture source) {{ float4 c = source.read(int2(at.position)); return float4(c.rgb * {v}, c.a); }}");
        let p = pn_model::plug::Package::parse(&m.to_string(), Some([("kernels.metal".to_string(), k)].into()), String::new()).unwrap();
        pn_model::plug::register(p, true, String::new()).unwrap().key.clone()
    };
    let key = plug("1.0");
    let mut n = heavy();
    n[1] = json!({"fx": key});
    let g = grade(&n);
    let first = sh.fresh(&g).0;
    sh.show(&g);
    assert!(sh.show(&g).1.kept >= 1, "what stands before it is kept");
    plug("0.5");
    let (px, _) = sh.show(&g);
    assert!(px != first && px == sh.fresh(&g).0, "the changed one is drawn");
    plug("1.0");
    assert!(sh.show(&g).0 == first);
}
