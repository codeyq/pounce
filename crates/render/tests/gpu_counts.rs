//! What a picture asks of the GPU, as counts: passes, draws, and the bytes that targets and kernels write. Nothing here is a time.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::count;
use pn_gpu::fourcc;
use pn_media::{FrameColor, Layout, PixelBuffer, VideoFrame};
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::sync::Arc;

const W: u32 = 640;
const H: u32 = 360;
fn px() -> u64 {
    (W * H) as u64
}
/// One frame, drawn twice: the first one may make what later ones only use.
fn counted(p: &ProjectRef, s: &SequenceRef, t: Time) -> count::Work {
    drawn(p, s, t, &opts(W, H)).0
}
/// The same, with the half floats of the picture.
fn drawn(p: &ProjectRef, s: &SequenceRef, t: Time, o: &RenderOpts) -> (count::Work, Vec<u16>) {
    let (f, g) = (scene_frame(Scene::Portrait, W as usize, H as usize), scene_frame(Scene::Vista, W as usize, H as usize));
    let first = s.video[0].clips[0].id;
    let plan = Plan::build(p, s, t, o);
    let q = &pn_gpu::gpu().main;
    let target = q.texture(W, H, pn_gpu::fmt::RGBA16F);
    let buf = q.buffer(px() as usize * 8);
    let mut last = count::Work::default();
    for _ in 0..2 {
        let before = count::work();
        let mut cmd = q.cmd("count");
        let (f, g) = (f.clone(), g.clone());
        let frames = move |n: &Need| Some(if n.clip == first { f.clone() } else { g.clone() });
        let info = Renderer::global().render(&mut cmd, &plan, &frames, &target, q).unwrap();
        assert!(info.complete, "{:?}", info.warnings);
        last = count::work() - before;
        cmd.copy_to_buffer(&target, &buf);
        cmd.commit().wait().unwrap();
    }
    (last, buf.read::<u16>(0, px() as usize * 4))
}
/// A second track that shows nothing: what lies under it is drawn into the frame, as it was before anything could end in the frame itself.
fn under_nothing(s: &Sequence, id: Id) -> SequenceRef {
    let title = Clip { id: id + 1, kind: ClipKind::Title, dur: Time::SECOND * 10, ..Default::default() };
    let mut s = s.clone();
    s.video.push(Arc::new(Track { id, clips: vec![Arc::new(title)], ..Default::default() }));
    Arc::new(s)
}
/// Two clips with a transition of a second around second 2, the incoming one at this size.
fn cut(tr: Transition, zoom: f32) -> (ProjectRef, SequenceRef) {
    let Setup { mut p, mut clip, w, h, rate } = Setup::new(W, H);
    let mut b = Clip { id: p.new_id(), start: Time::SECOND * 2, head: Some(tr), ..clip.clone() };
    if zoom != 1.0 {
        b.video.set(schemas::clip_video(), "zoom", [zoom, zoom, 0.0, 0.0], None).unwrap()
    }
    clip.dur = Time::SECOND * 2;
    let track = Track { id: p.new_id(), clips: vec![Arc::new(clip), Arc::new(b)], ..Default::default() };
    let id = p.add_sequence(Sequence { width: w, height: h, rate, video: vec![Arc::new(track)], ..Default::default() });
    let s = p.seq(id).unwrap().clone();
    (Arc::new(p), s)
}
fn transition(kind: &str) -> Transition {
    Transition { kind: kind.into(), dur: Time::SECOND, ..Default::default() }
}
/// Largest difference of two pictures.
fn apart(a: &[u16], b: &[u16]) -> f32 {
    let f = |x: &u16| half::f16::from_bits(*x).to_f32();
    a.iter().zip(b).map(|(x, y)| (f(x) - f(y)).abs()).fold(0.0, f32::max)
}
/// A clip that fills the frame is one draw in one pass, with a grade as well: nothing is drawn into a picture of its own first.
#[test]
fn a_plain_clip_is_one_draw() {
    let mut setup = Setup::new(W, H);
    let node = Node { id: 1, ..Default::default() };
    setup.clip.grade = Some(Arc::new(Grade { nodes: vec![node], ..Default::default() }));
    let (p, s) = setup.build();
    let w = counted(&p, &s, Time::SECOND);
    assert_eq!((w.passes, w.draws, w.kernels, w.copies, w.loaded, w.stored), (1, 1, 0, 0, 0, px() * 8), "{w:?}");
}
/// Distances to the outline of a picture are found with two floats a cell of half size.
#[test]
fn a_border_floods_two_floats() {
    let border = |v: serde_json::Value| {
        let mut setup = Setup::new(W, H);
        setup.clip.fx = vec![effect("border", v)];
        let (p, s) = setup.build();
        counted(&p, &s, Time::SECOND)
    };
    let w = border(json!({"width": 20, "position": "center", "radius": 0}));
    // seed, powers of two down to one, one again; the distances; the picture
    let flood = w.kernels - 2;
    assert!((5..=8).contains(&flood), "{w:?}");
    assert_eq!(w.written, px() / 4 * (flood * 8 + 4) + px() * 8, "{w:?}");
}
/// A transition that is all the frame shows ends in the frame: two pictures of its sides, and no third one that is drawn into the frame.
#[test]
fn a_transition_ends_in_the_frame() {
    for (kind, kernels) in [("cross_dissolve", 1), ("wipe", 2), ("push", 2), ("cover", 2), ("film_burn", 2), ("cube", 1)] {
        let (p, s) = cut(transition(kind), 1.0);
        let w = counted(&p, &s, Time::SECOND * 2);
        assert_eq!((w.passes, w.draws, w.loaded, w.stored), (2, 2, 0, 2 * px() * 8), "{kind}: {w:?}");
        assert!(w.kernels <= kernels, "{kind}: {w:?}");
        let over = under_nothing(&s, 900);
        let w = counted(&p, &over, Time::SECOND * 2);
        assert_eq!((w.passes, w.stored), (3, 3 * px() * 8), "{kind} under something: {w:?}");
    }
}
/// What is pushed covers everything, what slides is only drawn where it is, and what is blurred is not written as codes first.
#[test]
fn moves_write_what_is_read() {
    let of = |kind: &str| {
        let (p, s) = cut(transition(kind), 1.0);
        counted(&p, &s, Time::SECOND * 2)
    };
    // (24 frames a second, half a frame of shutter: 28 pixels of way at least, and as much again around it)
    let push = of("push");
    assert!(push.written % (H as u64 * 8) == 0 && push.written < (2 * W + 64) as u64 * H as u64 * 8, "{push:?}");
    for kind in ["cover", "slide"] {
        let w = of(kind);
        assert!(w.written < px() * 8 + px() * 10 * 6 / 10, "{kind}: {w:?}");
    }
    // a swing of some pixels is integrated in one go: the two pictures as light, and the frame
    let whip = of("whip_pan");
    assert_eq!((whip.kernels, whip.written), (2, 2 * px() * 8), "{whip:?}");
}
/// The same for effects on the finished picture, and nothing is copied that nobody has drawn.
#[test]
fn an_effect_ends_in_the_frame() {
    let of = |kind: &str, v: serde_json::Value| {
        let mut setup = Setup::new(W, H);
        setup.clip.fx = vec![effect(kind, v)];
        setup.build()
    };
    for (kind, v) in [
        ("invert", json!({})),
        ("tint", json!({})),
        ("border", json!({"width": 20})),
        ("vignette", json!({})),
        ("camera_shake", json!({})),
        ("chroma_key", json!({})),
        ("chroma_key", json!({"light_wrap": 40})),
        ("directional_blur", json!({})),
        ("noise_reduction", json!({"frames": 0})),
    ] {
        let (p, s) = of(kind, v);
        let w = counted(&p, &s, Time::SECOND);
        assert_eq!((w.passes, w.copies, w.loaded, w.stored), (1, 0, 0, px() * 8), "{kind}: {w:?}");
    }
    // a key that nothing softens has no picture of its matte (4 bytes a pixel), a bloom no pass that only weighs a level
    let (p, s) = of("chroma_key", json!({}));
    let w = counted(&p, &s, Time::SECOND);
    assert!(w.written < px() * 8 * 16 / 10, "{w:?}");
    let (p, s) = of("glow", json!({}));
    let w = counted(&p, &s, Time::SECOND);
    assert!(w.kernels <= 15, "{w:?}");
    // the neighbours of a temporal effect are pictures of their own
    let (p, s) = of("noise_reduction", json!({}));
    let w = counted(&p, &s, Time::SECOND);
    assert_eq!((w.passes, w.stored), (3, 3 * px() * 8), "{w:?}");
    // not where it is mixed with what it was made of
    let (p, s) = of("invert", json!({"mix": 50}));
    assert_eq!(counted(&p, &s, Time::SECOND).passes, 2);
}
/// Kernels that follow each other are put into one encoder; only a pass or a copy between them begins another one.
#[test]
fn kernels_share_an_encoder() {
    for (kind, most) in [("noise_reduction", 1), ("chroma_key", 1), ("glow", 1), ("border", 1), ("film_look", 1), ("beauty", 1)] {
        let mut setup = Setup::new(W, H);
        setup.clip.fx = vec![effect(kind, json!({}))];
        let (p, s) = setup.build();
        let w = counted(&p, &s, Time::SECOND);
        println!("{kind}: {} kernels, {} encoders", w.kernels, w.encoders);
        assert!(w.kernels > 4 && w.encoders <= most, "{kind}: {w:?}");
    }
    let (p, s) = cut(transition("morph_cut"), 1.0);
    let w = counted(&p, &s, Time::SECOND * 2);
    assert!(w.kernels > 20 && w.encoders == 1, "{w:?}");
}
/// Motion to several frames is looked for side by side: a step of all of them, then the next. Noise is measured beside the smaller pictures.
#[test]
fn independent_kernels_run_beside_each_other() {
    let of = |v: serde_json::Value| {
        let mut setup = Setup::new(W, H);
        setup.clip.fx = vec![effect("noise_reduction", v)];
        let (p, s) = setup.build();
        counted(&p, &s, Time::SECOND)
    };
    let (none, one, three) = (of(json!({"frames": 0})), of(json!({"frames": 1})), of(json!({"frames": 3})));
    println!("{none:?}\n{one:?}\n{three:?}");
    // noise beside the smaller picture, its level, two steps of the reduction
    assert_eq!((none.kernels, none.turns), (5, 4), "{none:?}");
    // two neighbours, six: more kernels, not more waiting (one after the other: as many as kernels)
    assert!(three.kernels > 2 * one.kernels && one.kernels > 45, "{one:?} {three:?}");
    assert!(one.turns == three.turns && one.turns < one.kernels / 2 + 3, "{one:?} {three:?}");
    let (p, s) = cut(transition("morph_cut"), 1.0);
    let w = counted(&p, &s, Time::SECOND * 2);
        assert!(w.turns <= 60, "{w:?}");
    // two blurs, or a blur and a measurement, of one picture
    for kind in ["glow", "halation", "film_look", "soft_focus", "tilt_shift", "beauty", "diffusion", "old_film"] {
        let mut setup = Setup::new(W, H);
        setup.clip.fx = vec![effect(kind, json!({}))];
        let (p, s) = setup.build();
        let w = counted(&p, &s, Time::SECOND);
        assert!(w.turns < w.kernels, "{kind}: {w:?}");
    }
}
/// What ends in the frame is, bit for bit, what would be drawn into it.
#[test]
fn it_is_the_same_picture() {
    deep();
    let same = |p: &ProjectRef, s: &SequenceRef, t: Time, what: &str, least: f32| {
        for transparent in [false, true] {
            let o = RenderOpts { transparent, ..opts(W, H) };
            let (a, b) = (drawn(p, s, t, &o), drawn(p, &under_nothing(s, 900), t, &o));
            let d = apart(&a.1, &b.1);
            // (over nothing a picture that is in part transparent was divided by its alpha and multiplied with it again)
            let least = if transparent { least.max(1e-5) } else { least };
            assert!(d <= least, "{what}, transparent {transparent}: {d}");
        }
    };
    for x in schemas::TRANSITIONS.iter().filter(|x| x.id != "audio_fade") {
        for (zoom, least) in [(1.0, 0.0), (0.6, 1e-5)] {
            for at in [1.7, 2.1] {
                let (p, s) = cut(transition(x.id), zoom);
                same(&p, &s, Time::from_secs(at), x.id, least)
            }
        }
    }
    for x in schemas::VIDEO_FX {
        let mut setup = Setup::new(W, H);
        setup.clip.fx = vec![Effect::new(77, x.id)];
        let (p, s) = setup.build();
        same(&p, &s, Time::SECOND, x.id, 0.0)
    }
}
/// A title of this text and style on black, at this size.
fn title(w: u32, h: u32, style: &serde_json::Value, filter: f32) -> (ProjectRef, SequenceRef) {
    let Setup { mut p, w, h, rate, .. } = Setup::new(w, h);
    let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, dur: Time::SECOND * 10, ..Default::default() };
    for (k, v) in style.as_object().unwrap() {
        c.gen_params.set_json(schemas::title(), k, v, None).unwrap()
    }
    c.video.set(schemas::clip_video(), "filter", [filter, 0.0, 0.0, 0.0], None).unwrap();
    let track = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let id = p.add_sequence(Sequence { width: w, height: h, rate, video: vec![Arc::new(track)], ..Default::default() });
    let s = p.seq(id).unwrap().clone();
    (Arc::new(p), s)
}
fn one(p: &ProjectRef, s: &SequenceRef, t: Time, o: &RenderOpts) -> (count::Work, Vec<u16>) {
    let plan = Plan::build(p, s, t, o);
    let q = &pn_gpu::gpu().main;
    let target = q.texture(o.w, o.h, pn_gpu::fmt::RGBA16F);
    let buf = q.buffer((o.w * o.h) as usize * 8);
    let before = count::work();
    let mut cmd = q.cmd("count");
    let info = Renderer::global().render(&mut cmd, &plan, &|_: &Need| None, &target, q).unwrap();
    let w = count::work() - before;
    assert!(info.complete, "{:?}", info.warnings);
    cmd.copy_to_buffer(&target, &buf);
    cmd.commit().wait().unwrap();
    (w, buf.read::<u16>(0, (o.w * o.h) as usize * 4))
}
/// A title is drawn where it is, not a whole frame of it; the picture is the same, bit for bit (coloured letters, whose places in their atlas are worked
/// out across the triangle, to the last bit of a half float).
#[test]
fn a_title_is_drawn_where_it_is() {
    // the title of the budget of 8K, and others that are soft, boxed, coloured, on two lines, at the edges, alone in a corner
    let styles = [
        json!({"text": "Sayram Lake 2026\n赛里木湖的清晨", "size": 104, "shadow": 1, "stroke_width": 4, "anim_in": 7, "anim_in_dur": 2.0}),
        json!({"text": "Over the edge of everything that there is", "size": 300, "glow": 1}),
        json!({"text": "🌄 sun 🌅", "size": 90, "box": 1, "shadow": 1}),
        json!({"text": "corner", "size": 40, "position": [0.95, 0.97]}),
        json!({"text": "gone", "size": 40, "position": [3.0, 0.5]}),
    ];
    for (i, style) in styles.iter().enumerate() {
        for (w, h) in [(7680, 4320), (1280, 720), (999, 563)] {
            for t in [0.35, 4.0] {
                for transparent in [false, true] {
                    let o = RenderOpts { transparent, ..opts(w, h) };
                    let t = Time::from_secs(t);
                    let (p, s) = title(w, h, style, 0.0);
                    // twice: a title at rest is kept when it is asked for again
                    let first = one(&p, &s, t, &o);
                    assert!(one(&p, &s, t, &o).1 == first.1, "{i} {w}x{h}");
                    // (with a filter of its own it is a picture of the whole frame, as it was)
                    let (p, s) = title(w, h, style, 1.0);
                    let whole = one(&p, &s, t, &o);
                    let (d, last) = (apart(&first.1, &whole.1), if i == 2 { 0.0005 } else { 0.0 });
                    assert!(d <= last, "{i} {w}x{h} at {t:?}: {d}");
                    let frame = (w * h) as u64 * 8;
                    if w == 7680 && i == 0 {
                        // the frame itself, the letters and what they are made of; in front of it a whole frame more
                        println!("{} of {} bytes stored", first.0.stored, whole.0.stored);
                        assert!(whole.0.stored >= 2 * frame, "{:?}", whole.0);
                        assert!(first.0.stored < frame + frame / 4, "{:?}", first.0);
                    }
                }
            }
        }
    }
}
/// A gamma of one takes no power of every pixel (that is a flag of the program); what the power made of it is the same to the last bit of a half float.
#[test]
fn a_gamma_of_one() {
    let graded = |gamma: f32, space: &str| {
        let mut setup = Setup::space(W, H, space);
        let nodes = (1..=4).map(|id| {
            let mut n = Node { id, inputs: vec![id - 1], ..Default::default() };
            for (k, v) in [("gain", [1.05, 1.0, 0.95, 1.0]), ("lift", [0.0, 0.0, 0.01, 0.0]), ("gamma", [1.0, 1.0, 1.0, gamma])] {
                n.params.set(schemas::node(), k, v, None).unwrap()
            }
            n
        });
        setup.clip.grade = Some(Arc::new(Grade { nodes: nodes.collect(), output: 4, ..Default::default() }));
        let (p, s) = setup.build();
        drawn(&p, &s, Time::SECOND, &opts(W, H)).1
    };
    for space in ["rec709", "slog3-sgamut3cine"] {
        // (as near to one as a float comes, so that the power is taken)
        let (without, with) = (graded(1.0, space), graded(1.0 + f32::EPSILON, space));
        let d = apart(&without, &with);
        // (a last bit of what is above one is 0.00098)
        assert!(d <= 0.001, "{space}: {d}");
    }
    let flag = |gamma: f32| {
        let mut n = Node { id: 1, ..Default::default() };
        n.params.set(schemas::node(), "gain", [1.05, 1.0, 0.95, 1.0], None).unwrap();
        n.params.set(schemas::node(), "gamma", [1.0, 1.0, 1.0, gamma], None).unwrap();
        let g = Grade { nodes: vec![n], output: 1, ..Default::default() };
        let space = pn_color::find_space("rec709").unwrap().space;
        pn_render::grade::compile(&g, Time::ZERO, space, 16.0 / 9.0, pn_render::luts::LutStore::global()).ops[0][3] & pn_render::grade::fl::GAMMA != 0
    };
    assert!(!flag(1.0) && flag(1.1));
}
/// Grain as the picture has it costs deband one kernel at half the size and what blurs it there: less than half of a picture that is written.
#[test]
fn matched_grain_is_measured_small() {
    let of = |v: f64| {
        let mut setup = Setup::new(W, H);
        setup.clip.fx = vec![effect("deband", json!({"strength": 100, "radius": 48, "match_grain": v}))];
        let (p, s) = setup.build();
        counted(&p, &s, Time::SECOND)
    };
    let (a, b) = (of(0.0), of(100.0));
    println!("{a:?}\n{b:?}");
    assert!(b.kernels - a.kernels <= 6 && b.written - a.written < px() * 8 / 2 && b.passes >= a.passes, "{a:?} {b:?}");
}
/// A picture of a camera at this size, 4:2:0 in 10 bits (an even grey).
fn recorded(w: u32, h: u32) -> pn_media::FrameRef {
    let mut pb = PixelBuffer::new(w, h, fourcc(b"x420")).unwrap();
    for plane in 0..2 {
        let v = (if plane == 0 { 400u16 } else { 512 } << 6).to_le_bytes();
        pb.map_write(plane, |d, _| d.chunks_exact_mut(2).for_each(|t| t.copy_from_slice(&v))).unwrap()
    }
    let pb = pb.freeze();
    let planes = (0..2).map(|i| pb.texture(i, PixelBuffer::plane_format(pb.format(), i).unwrap()).unwrap()).collect();
    let layout = Layout::BiPlanar { chroma_w: 2, chroma_h: 2, bits: 10 };
    let (dur, color) = (FrameRate::new(24, 1).frame_dur(), FrameColor { matrix: 1, full_range: false, ..Default::default() });
    Arc::new(VideoFrame { pb, index: 0, pts: Time::ZERO, dur, crop: [0.0, 0.0, w as f32, h as f32], layout, color, planes, concealed: false })
}
fn graded(w: u32, h: u32) -> (ProjectRef, SequenceRef) {
    let mut s = Setup::new(w, h);
    let node = |id: Id| {
        let mut n = Node { id, inputs: vec![id - 1], ..Default::default() };
        n.params.set(n.schema(), "exposure", [0.2, 0.0, 0.0, 0.0], None).unwrap();
        n
    };
    s.clip.grade = Some(Arc::new(Grade { output: 4, nodes: (1..=4).map(node).collect(), ..Default::default() }));
    s.build()
}
/// What a frame of a 4K60 delivery costs between the decoder's buffer and the encoder's: one draw, one kernel. The picture between them (66.4 MB) is written
/// and read once; nothing is copied.
#[test]
fn a_delivered_frame() {
    let (w, h) = (3840u32, 2160u32);
    let (p, s) = graded(w, h);
    let f = recorded(w, h);
    let o = RenderOpts { quality: Quality::High, ..opts(w, h) };
    let q = &pn_gpu::gpu().main;
    let mut seen = (count::Work::default(), vec![]);
    for _ in 0..2 {
        let plan = Plan::build(&p, &s, Time::SECOND, &o);
        let pb = PixelBuffer::new(w, h, fourcc(b"x420")).unwrap();
        let tex = plan.target(q, pn_gpu::fmt::RGBA16F);
        let before = count::work();
        let mut cmd = q.cmd("export");
        let f = f.clone();
        let (_, steps) = count::steps(|| {
            let info = Renderer::global().render(&mut cmd, &plan, &move |_: &Need| Some(f.clone()), &tex, q).unwrap();
            assert!(info.complete, "{:?}", info.warnings);
            to_pixel_buffer(&mut cmd, &tex, &pb, 1, Levels::Video, 1).unwrap()
        });
        seen = (count::work() - before, steps);
        cmd.commit().wait().unwrap();
    }
    let (n, steps) = seen;
    let px = (w * h) as u64;
    steps.iter().for_each(|s| println!("{} {:?} given {} bytes", s.label, s.size, s.read));
    assert_eq!((n.passes, n.draws, n.kernels, n.copies, n.turns, n.loaded, n.stored), (1, 1, 1, 0, 1, 0, px * 8), "{n:?}");
    // the decoder's planes (and the tables of the grade); the picture between
    let given: Vec<u64> = steps.iter().map(|s| s.read).collect();
    assert!(given[0] >= px * 3 && given[0] < px * 3 + (4 << 20) && given[1] == px * 8, "{given:?}");
}
/// 8K in a 4K viewer: one draw, from the planes themselves; nothing the size of the recording is written.
#[test]
fn a_frame_of_8k_in_a_viewer() {
    let (w, h) = (3840u32, 2160u32);
    let (p, s) = graded(7680, 4320);
    let f = recorded(7680, 4320);
    let q = &pn_gpu::gpu().main;
    let mut seen = (count::Work::default(), vec![]);
    for (format, bytes) in [(pn_gpu::fmt::RGBA16F, 8), (pn_gpu::fmt::BGR10A2, 4)] {
        for _ in 0..2 {
            let plan = Plan::build(&p, &s, Time::SECOND, &RenderOpts { live: true, quality: Quality::Normal, ..opts(w, h) });
            let tex = plan.target(q, format);
            assert!(!tex.writable(), "it is only drawn into");
            let before = count::work();
            let mut cmd = q.cmd("viewer");
            let f = f.clone();
            let (_, steps) = count::steps(|| {
                let info = Renderer::global().render(&mut cmd, &plan, &move |_: &Need| Some(f.clone()), &tex, q).unwrap();
                assert!(info.complete, "{:?}", info.warnings)
            });
            seen = (count::work() - before, steps);
            cmd.commit().wait().unwrap();
        }
        let (n, steps) = &seen;
        steps.iter().for_each(|s| println!("{} {:?} given {} bytes", s.label, s.size, s.read));
        assert_eq!((n.passes, n.draws, n.kernels, n.copies, n.loaded, n.stored), (1, 1, 0, 0, 0, (w * h) as u64 * bytes), "{n:?}");
        let planes = 7680 * 4320 * 3u64;
        assert!(steps[0].read >= planes && steps[0].read < planes + (4 << 20), "{}", steps[0].read);
    }
}
/// Pictures of layers are drawn and then read: the GPU keeps them compressed. What a kernel may end in is not.
#[test]
fn what_a_frame_is_drawn_into() {
    let q = &pn_gpu::gpu().main;
    let of = |p: &ProjectRef, s: &SequenceRef| Plan::build(p, s, Time::SECOND * 2, &opts(W, H)).target(q, pn_gpu::fmt::RGBA16F).writable();
    let (p, s) = graded(W, H);
    assert!(!of(&p, &s));
    let mut setup = Setup::new(W, H);
    setup.clip.fx = vec![effect("invert", json!({}))];
    let (p, s) = setup.build();
    assert!(of(&p, &s));
    let (p, s) = cut(transition("cross_dissolve"), 1.0);
    assert!(of(&p, &s));
    // under something else nothing ends in the frame
    assert!(!of(&p, &under_nothing(&s, 900)));
}
/// What a Gaussian is at borders that are repeated or wrapped round costs, by the kernels and the bytes of one at mirrored borders (which has nothing beyond them):
/// clamped ones the same kernels and a few lines more of every level; wrapped ones one kernel for the neighbours of the picture, and one more where the levels
/// are not whole texels any more.
#[test]
fn borders_of_a_gaussian_cost_what_they_need() {
    // radius, kernels of a mirrored one, what a wrapped one has more (360 lines are 45 after three times the half)
    for (radius, kernels, more) in [(20.0, 2, 1), (60.0, 5, 1), (120.0, 6, 1), (240.0, 7, 2), (480.0, 8, 2)] {
        let of = |edge: &str| {
            let mut setup = Setup::new(W, H);
            setup.clip.fx = vec![effect("gaussian_blur", json!({"radius": radius, "edge": edge}))];
            let (p, s) = setup.build();
            counted(&p, &s, Time::SECOND)
        };
        let [mirror, clamp, wrap] = ["mirror", "clamp", "wrap"].map(of);
        println!("radius {radius}: mirror {} kernels, {:.2} MB; clamp {}, {:.2} MB; wrap {}, {:.2} MB", mirror.kernels, mirror.written as f64 / 1e6, clamp.kernels, clamp.written as f64 / 1e6, wrap.kernels, wrap.written as f64 / 1e6);
        assert_eq!((mirror.kernels, clamp.kernels, wrap.kernels), (kernels, kernels, kernels + more), "{radius}");
        assert_eq!((clamp.passes, wrap.passes, clamp.copies + wrap.copies), (mirror.passes, mirror.passes, mirror.copies * 2));
        assert!(clamp.written as f64 <= mirror.written as f64 * 1.02, "{radius}: {clamp:?} and {mirror:?}");
        assert!(wrap.written <= mirror.written + px() * 8 * 12 / 10, "{radius}: {wrap:?} and {mirror:?}");
    }
}
