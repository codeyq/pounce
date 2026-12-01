//! cm-override, cm-data-levels: how one clip reads its recording, over what its medium says. The codes of a ramp are exact with the levels that were said
//! (10 bit, 64 to 940 or 0 to 1023), wherever the clip stands: beside another one of the same recording, in a transition, in a nested timeline, with the
//! small copy in place of the recording; and no picture that is kept is one of the other reading.
use pn_base::*;
use pn_gpu::*;
use pn_media::*;
use pn_model::camera_rules::Reading;
use pn_model::*;
use pn_render::*;
use std::sync::{Arc, Mutex, MutexGuard};

const W: u32 = 1024;
const H: u32 = 16;
/// One after the other: pictures of nodes are kept for all of them.
fn turn() -> MutexGuard<'static, ()> {
    static T: Mutex<()> = Mutex::new(());
    T.lock().unwrap_or_else(|e| e.into_inner())
}
/// Grey: the code of each column is its number. `full`: the levels that the file says it has.
fn ramp(full: bool) -> FrameRef {
    let mut pb = PixelBuffer::new(W, H, fourcc(if full { b"xf44" } else { b"x444" })).unwrap();
    for plane in 0..2 {
        pb.map_write(plane, |d, bpr| {
            for y in 0..H as usize {
                for x in 0..W as usize {
                    match plane {
                        0 => d[y * bpr + x * 2..][..2].copy_from_slice(&((x as u16) << 6).to_le_bytes()),
                        _ => (0..2).for_each(|k| d[y * bpr + x * 4 + k * 2..][..2].copy_from_slice(&(512u16 << 6).to_le_bytes())),
                    }
                }
            }
        })
        .unwrap()
    }
    let pb = pb.freeze();
    let planes = (0..2).map(|i| pb.texture(i, PixelBuffer::plane_format(pb.format(), i).unwrap()).unwrap()).collect();
    let layout = Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 10 };
    let color = FrameColor { matrix: 1, full_range: full, ..Default::default() };
    Arc::new(VideoFrame { pb, index: 0, pts: Time::ZERO, dur: Time::SECOND, crop: [0.0, 0.0, W as f32, H as f32], layout, color, planes, concealed: false })
}
/// What a code is with these levels.
fn means(code: f64, full: bool) -> f64 {
    if full { code / 1023.0 } else { (code - 64.0) / 876.0 }
}
struct Kit {
    p: Project,
    media: Id,
    seq: Id,
    full: bool,
}
impl Kit {
    /// One recording, whose file says `full`, and an empty timeline in its own codes.
    fn new(full: bool) -> Kit {
        let mut p = Project::default();
        (p.color.working, p.color.output, p.color.drt) = ("rec709".into(), "rec709".into(), "none".into());
        let video = VideoStream { width: W, height: H, coded_w: W, coded_h: H, par: 1.0, rate: FrameRate::new(50, 1), frames: 1000, duration: Time::SECOND * 20, bit_depth: 10, chroma: 444, ..Default::default() };
        let info = MediaInfo { video: vec![video], duration: Time::SECOND * 20, color_space: "rec709".into(), range_hint: -1, ..Default::default() };
        let media = p.add_media(MediaItem { name: "m".into(), path: "/ramp".into(), info, ..Default::default() });
        let seq = p.add_sequence(Sequence { width: W, height: H, rate: FrameRate::new(50, 1), ..Default::default() });
        Kit { p, media, seq, full }
    }
    /// A clip of it on a track of its own, above the others: `start` in seconds, one second long.
    fn clip(&mut self, start: i64, input: Reading) -> Id {
        let id = self.p.new_id();
        let c = Clip { id, media: self.media, start: Time::SECOND * start, dur: Time::SECOND, src_in: Time::SECOND, input, ..Default::default() };
        let t = Track { id: self.p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
        self.p.seq_mut(self.seq).unwrap().video.push(Arc::new(t));
        id
    }
    fn set(&mut self, id: Id, f: impl FnOnce(&mut Clip)) {
        f(self.p.clip_mut(self.seq, id).unwrap())
    }
    fn plan(&self, t: Time, o: RenderOpts) -> Plan {
        let p = Arc::new(self.p.clone());
        Plan::build(&p, p.seq(self.seq).unwrap(), t, &o)
    }
    fn opts() -> RenderOpts {
        RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) }
    }
    /// The middle row.
    fn shown(&self, t: Time, o: RenderOpts) -> Vec<f64> {
        let plan = self.plan(t, o);
        let (f, q) = (ramp(self.full), &gpu().main);
        let target = q.texture(W, H, fmt::RGBA32F);
        let mut cmd = q.cmd("ramp");
        let info = Renderer::global().render(&mut cmd, &plan, &move |_: &Need| Some(f.clone()), &target, q).unwrap();
        cmd.commit().wait().unwrap();
        assert!(info.complete && info.warnings.is_empty(), "{:?}", info.warnings);
        let img = read_image(q, &target, "rec709").unwrap();
        let row = &img.px[(H / 2 * W) as usize..][..W as usize];
        assert!(row.iter().all(|p| (p[0] - p[1]).abs() < 1e-5 && (p[1] - p[2]).abs() < 1e-5), "grey");
        row.iter().map(|p| p[1] as f64).collect()
    }
    #[track_caller]
    fn is(&self, t: Time, want: impl Fn(usize) -> f64, what: &str) {
        for (x, v) in self.shown(t, Kit::opts()).iter().enumerate() {
            assert!((v - want(x)).abs() < 2e-5, "{what}: code {x} is {v:.5} instead of {:.5}", want(x));
        }
    }
}
fn read(full: Option<bool>) -> Reading {
    Reading { full, ..Default::default() }
}
const HALF: Time = Time(FLICKS / 2);
/// What the file says, over that what its medium says, over that what the clip says: the ramps 64 to 940 and 0 to 1023 are 0 to 1 exactly.
#[test]
fn the_levels_of_one_clip() {
    for file in [false, true] {
        for medium in [None, Some(false), Some(true)] {
            for said in [None, Some(false), Some(true)] {
                let mut k = Kit::new(file);
                k.p.media_mut(k.media).unwrap().range_override = medium;
                let (id, _) = (k.clip(0, read(said)), k.clip(1, read(None)));
                let (a, b) = (said.or(medium).unwrap_or(file), medium.unwrap_or(file));
                k.is(HALF, |x| means(x as f64, a), &format!("file {file}, medium {medium:?}, clip {said:?}"));
                k.is(HALF + Time::SECOND, |x| means(x as f64, b), "another clip of it");
                // the code that went in is the one that comes out
                let v = k.shown(HALF, Kit::opts());
                let codes: Vec<f64> = v.iter().map(|v| if a { v * 1023.0 } else { v * 876.0 + 64.0 }).collect();
                assert!(codes.iter().enumerate().all(|(x, c)| c.round() == x as f64 && (c - x as f64).abs() < 0.02), "exact");
                // and back
                k.set(id, |c| c.input = Reading::default());
                k.is(HALF, |x| means(x as f64, b), "set back");
            }
        }
    }
}
/// Two clips of one recording, at the same moment of it, each with its own levels: both in one picture, and one dissolving into the other.
#[test]
fn both_readings_in_one_picture() {
    let mut k = Kit::new(false);
    let _below = k.clip(0, read(Some(true)));
    let above = k.clip(0, read(None));
    // the one above covers the left half
    k.set(above, |c| c.video.set(schemas::clip_video(), "crop", [0.0, 512.0, 0.0, 0.0], None).unwrap());
    let o = k.shown(HALF, Kit::opts());
    for (x, v) in o.iter().enumerate().filter(|x| x.0.abs_diff(512) > 2) {
        let want = means(x as f64, x > 512);
        assert!((v - want).abs() < 2e-5, "code {x}: {v} instead of {want}");
    }
    // who makes RGB of a frame before it is drawn is asked for each reading
    let n = |k: &Kit| k.plan(HALF, Kit::opts()).all_needs().iter().map(|n| n.levels).collect::<Vec<_>>();
    assert_eq!(n(&k), [Some(true), None]);
    k.set(above, |c| c.input = read(Some(true)));
    assert_eq!(n(&k), [Some(true)]);
    // half of each
    k.set(above, |c| {
        c.input = read(None);
        c.video.reset("crop");
        c.video.set(schemas::clip_video(), "opacity", [50.0, 0.0, 0.0, 0.0], None).unwrap();
    });
    k.is(HALF, |x| (means(x as f64, true) + means(x as f64, false)) / 2.0, "half of each");
}
/// With the small copy in place of the recording, and in a nested timeline.
#[test]
fn the_small_copy_and_the_nested_timeline_are_read_alike() {
    let mut k = Kit::new(false);
    let id = k.clip(0, read(Some(true)));
    k.p.media_mut(k.media).unwrap().proxy_path = "/ramp-small".into();
    let o = RenderOpts { proxy: true, ..Kit::opts() };
    assert_eq!(k.plan(HALF, o.clone()).needs[0].path, "/ramp-small");
    let (small, own) = (k.shown(HALF, o.clone()), k.shown(HALF, Kit::opts()));
    assert!(small == own && (own[512] - means(512.0, true)).abs() < 2e-5);
    k.set(id, |c| c.input = Reading::default());
    assert!((k.shown(HALF, o)[512] - means(512.0, false)).abs() < 2e-5);
    // nested
    k.set(id, |c| c.input = read(Some(true)));
    let (inner, nested) = (k.seq, k.p.new_id());
    let c = Clip { id: nested, kind: ClipKind::Compound, sequence: inner, dur: Time::SECOND, ..Default::default() };
    let t = Track { id: k.p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    k.seq = k.p.add_sequence(Sequence { width: W, height: H, rate: FrameRate::new(50, 1), video: vec![Arc::new(t)], ..Default::default() });
    // (a nested timeline is a picture of half floats on its way)
    for (x, v) in k.shown(HALF, Kit::opts()).iter().enumerate() {
        assert!((v * 1023.0 - x as f64).abs() < 0.26, "nested: {x} is {}", v * 1023.0);
    }
}
/// Every picture that is kept is told apart by how the clip is read, and by nothing that was taken back.
#[test]
fn kept_pictures_are_of_the_reading() {
    let _t = turn();
    let mut k = Kit::new(false);
    let id = k.clip(0, Reading::default());
    let key = |k: &Kit| k.plan(HALF, Kit::opts()).identity().unwrap().key;
    let none = key(&k);
    let all = [read(Some(true)), read(Some(false)), Reading { space: "nlog".into(), full: None, ..Default::default() }, Reading { space: "nlog".into(), full: Some(true), ..Default::default() }, Reading { space: "slog3-sgamut3cine".into(), full: None, ..Default::default() }];
    let mut seen = vec![none];
    for r in &all {
        k.set(id, |c| c.input = r.clone());
        let now = key(&k);
        assert!(!seen.contains(&now), "{r:?}");
        seen.push(now);
    }
    k.set(id, |c| c.input = Reading::default());
    assert!(key(&k) == none, "the one it was");
    // what nodes made of one reading is not seen in another one: the frame stands still, with a node that takes work
    let s = schemas::node();
    let mut g = Grade::default();
    for (n, v) in [(1, ("nr_luma", 40.0)), (2, ("exposure", 0.2))] {
        let mut x = Node { id: n, inputs: vec![n - 1], ..Default::default() };
        x.params.set_f(s, v.0, v.1).unwrap();
        g.nodes.push(x);
        g.output = n;
    }
    k.set(id, |c| c.grade = Some(Arc::new(g)));
    for r in all.iter().chain([&Reading::default()]) {
        k.set(id, |c| c.input = r.clone());
        let o = || RenderOpts { exact: false, ..Kit::opts() };
        let kept = k.shown(HALF, o());
        let again = k.shown(HALF, o());
        Renderer::forget_nodes();
        let fresh = k.shown(HALF, o());
        assert!(kept == fresh && again == fresh, "{r:?}");
    }
}
