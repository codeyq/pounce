//! What is on the screen of a large photo is drawn alone while something is dragged: pixel by pixel as it is in the whole picture.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
mod photos;
use photos::*;
use pn_base::Id;
use pn_engine::playback::ViewSettings;
use pn_gpu::fmt;
use pn_model::*;
use pn_render::{Plan, RenderOpts, Renderer};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const SIZE: (u32, u32) = (3000, 2000);
/// Edges, fine detail, colours beside black and white: what effects that look around themselves change.
fn scene(x: u32, y: u32) -> [f64; 3] {
    let (u, v) = (x as f64, y as f64);
    let fine = ((u * 0.9).sin() * (v * 0.7).cos()) * 0.06;
    let edge = if ((x / 130) + (y / 90)) % 2 == 0 { 0.45 } else { 0.05 };
    [edge + fine + 0.1 * (u / SIZE.0 as f64), edge * 0.9 + fine, edge * 0.7 + 0.12 * (v / SIZE.1 as f64)].map(|v| v.clamp(0.0, 1.0))
}
struct Shown {
    d: Desk,
    seq: SequenceRef,
    clip: Id,
    said: String,
}
fn shown(name: &str) -> Shown {
    let d = desk(name);
    let p = d.dir.join("DSC_1.DNG");
    dng::write(&p, SIZE.0, SIZE.1, "2026:09:03 06:45:12", scene);
    let id = d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": [id]}));
    d.f.call("photo", json!({"op": "auto", "album": "A"}));
    let seq = d.f.app.project().seq(o["album"].as_str().unwrap().strip_prefix("timeline:").unwrap().parse().unwrap()).unwrap().clone();
    let said = o["added"][0]["clip"].as_str().unwrap().to_string();
    Shown { clip: seq.video[0].clips[0].id, d, seq, said }
}
impl Shown {
    fn edit(&self, v: Value) {
        self.d.f.call("photo", json!({"op": "edit", "ids": [self.said], "values": v}));
    }
    fn plan(&self, w: u32, h: u32) -> Plan {
        let p = self.d.f.app.project();
        let seq = p.seq(self.seq.id).unwrap().clone();
        let at = seq.clip(self.clip).unwrap().start;
        Plan::build(&p, &seq, at, &RenderOpts { exact: true, ..RenderOpts::new(w, h) })
    }
}
#[test]
fn a_part_is_as_it_is_in_the_whole_picture() {
    let s = shown("seen");
    let e = &s.d.f.app.engine;
    let seen = [1400, 900, 260, 180];
    // (how many pixels of a hundred may be another one: what is read between two pixels is rounded to a part of 256 by the GPU, which shows on the dark side of a hard edge, and
    // decides where a rim is looked for)
    let looks = [
        ("light", json!({"exposure": 0.4, "contrast": 20, "highlights": -40, "shadows": 30}), 0.0),
        // (as Pounce 2 renders, a pixel or two of 46,800 are 0.6 of a step apart: it makes more of the colour at a hard edge; Pounce 0.4)
        ("sharpening", json!({"sharpening": 60}), 0.01),
        // (fourteen pixels, by 0.8 of a step; with Pounce five)
        ("rims", json!({"purple_fringe": 60}), 0.04),
        ("aberration", json!({"aberration_red": 40, "aberration_blue": -30, "purple_fringe": 0}), 1.0),
        ("aberration and rims", json!({"purple_fringe": 60}), 1.0),
        ("vignette", json!({"purple_fringe": 0, "aberration_red": 0, "aberration_blue": 0, "vignette": 60}), 0.01),
        ("grey", json!({"black_and_white": 100}), 0.0),
        ("texture", json!({"texture": 50, "clarity": 30}), 0.0),
    ];
    for (name, v, some) in looks {
        s.edit(v);
        let plan = s.plan(SIZE.0, SIZE.1);
        let part = Renderer::global().part_of(&plan, seen).unwrap_or_else(|| panic!("{name}: all of it is drawn"));
        assert!(part[2] < SIZE.0 && part[0] <= seen[0] && part[1] <= seen[1], "{part:?}");
        let whole = e.picture_part(&plan, fmt::RGBA16F, seen).unwrap().image;
        let alone = e.picture_part(&plan.cut(part), fmt::RGBA16F, [seen[0] - part[0], seen[1] - part[1], seen[2], seen[3]]).unwrap().image;
        let off: Vec<f32> = whole.px.iter().zip(&alone.px).map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs() * 255.0).fold(0.0, f32::max)).collect();
        let most = off.iter().fold(0.0f32, |a, b| a.max(*b));
        let other = 100.0 * off.iter().filter(|x| **x >= 0.5).count() as f32 / off.len() as f32;
        println!("{name}: {part:?}, {most:.2} of a step of 8 bits apart at the most, {other:.2} % of the pixels by half a step");
        let range = whole.px.iter().fold([1.0f32, 0.0], |r, p| [r[0].min(p[1]), r[1].max(p[1])]);
        assert!(range[1] - range[0] > 0.2, "{name}: nothing is seen");
        assert!(other <= some, "{name}: {most:.2} steps of 8 bits apart, {other:.2} % of the pixels");
    }
    // what depends on all of it is drawn with all of it
    s.edit(json!({"dehaze": 40}));
    assert!(Renderer::global().part_of(&s.plan(SIZE.0, SIZE.1), seen).is_none());
    s.edit(json!({"dehaze": 0}));
    assert!(Renderer::global().part_of(&s.plan(SIZE.0, SIZE.1), seen).is_some());
    assert!(Renderer::global().part_of(&s.plan(SIZE.0, SIZE.1), [0, 0, SIZE.0, SIZE.1]).is_none());
}
/// A photo for a file is drawn some rows at a time, and never there as a whole (`pn_render::render_rows`). Its rows are those of the picture that is drawn at once, bit for bit:
/// as it came in, with steps that look around themselves before the last one, turned, as a part of it, and where it is transparent.
#[test]
fn rows_for_a_file_are_those_of_the_whole_picture() {
    let s = shown("rows");
    let e = &s.d.f.app.engine;
    let bits = |p: &[f32; 4]| p.map(f32::to_bits);
    let same_of = |name: &str, seq: Id, clip: Id, (w, h): (u32, u32)| {
        let p = s.d.f.app.project();
        let seq = p.seq(seq).unwrap().clone();
        let at = seq.clip(clip).unwrap().start;
        let o = RenderOpts { quality: pn_render::Quality::High, exact: true, output: Some("srgb".into()), ..RenderOpts::new(w, h) };
        let plan = Plan::build(&p, &seq, at, &o);
        // (all of it; and a part that begins and ends at odd places)
        let (q, set) = (&pn_gpu::gpu().background, e.frames.collect(&plan));
        for part in [[0, 0, w, h], [w / 10 | 1, h / 6 | 1, w * 2 / 5 | 1, h * 5 / 9 | 1]] {
            // (with everything that is kept on its way to it)
            let whole = pn_render::render_part_in(q, &plan, &e.frames.lookup(&set), fmt::RGBA32F, part).unwrap().0;
            let (mut got, mut parts) = (vec![[0f32; 4]; whole.px.len()], vec![]);
            let drawn = pn_render::render_rows(q, &plan, &e.frames.lookup(&set), fmt::RGBA32F, part, &mut |from, px| {
                parts.push((from, px.len() / part[2] as usize));
                got[from * part[2] as usize..][..px.len()].copy_from_slice(px)
            });
            assert!(drawn.unwrap().is_some_and(|i| i.complete), "{name}: it is drawn whole");
            // (in parts, one behind the other)
            assert!(parts.len() >= 2 && parts.iter().try_fold(0, |at, p| (p.0 == at).then_some(at + p.1)) == Some(part[3] as usize), "{name}: {parts:?}");
            let other: Vec<usize> = (0..got.len()).filter(|i| bits(&got[*i]) != bits(&whole.px[*i])).collect();
            assert!(other.is_empty(), "{name} {part:?}: {} of {} pixels are others, the first in row {}", other.len(), got.len(), other[0] / part[2] as usize);
            let range = whole.px.iter().fold([1.0f32, 0.0], |r, p| [r[0].min(p[1]), r[1].max(p[1])]);
            assert!(range[1] - range[0] > 0.2, "{name}: nothing is seen");
        }
    };
    let same = |name: &str| same_of(name, s.seq.id, s.clip, SIZE);
    same("as its camera showed it");
    for (name, v) in [
        ("light", json!({"exposure": 0.4, "contrast": 20, "highlights": -40, "shadows": 30})),
        ("details", json!({"sharpening": 60, "texture": 50, "clarity": 30})),
        ("rims", json!({"purple_fringe": 60, "aberration_red": 40, "aberration_blue": -30})),
        ("a vignette and grain", json!({"vignette": 60, "grain": 30})),
        ("grey, without haze", json!({"black_and_white": 100, "dehaze": 40})),
        ("midtones", json!({"mid_detail": 30, "nr_luma": 20})),
        ("turned", json!({"straighten": 2})),
    ] {
        s.edit(v);
        same(name)
    }
    s.d.f.call("photo", json!({"op": "mask", "ids": [s.said], "part": "linear", "values": {"exposure": -1}}));
    s.d.f.call("photo", json!({"op": "mask", "ids": [s.said], "part": "radial", "values": {"exposure": 1, "clarity": 30}}));
    s.d.f.call("photo", json!({"op": "repair", "ids": [s.said], "how": "heal", "points": [[0.3, 0.3]], "radius": 0.02}));
    same("masks and a repair");
    // one that is transparent in places, with a step that looks around itself behind another one, and with one that weighs what it sees by that
    let (file, (w, h)) = (s.d.dir.join("holes.png"), (1800, 1400));
    let px = (0..w * h).map(|i| { let ((x, y), c) = ((i % w, i / w), scene(i % w, i / w).map(|v| v as f32)); [c[0], c[1], c[2], if (x / 40 + y / 40) % 3 == 0 { 0.35 } else { 1.0 }] }).collect();
    pn_media::save_image(&file, &pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let id = s.d.f.call("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
    let o = s.d.f.call("photo", json!({"op": "album", "name": "B", "ids": [id]}));
    let (seq, said) = (o["album"].as_str().unwrap().strip_prefix("timeline:").unwrap().parse().unwrap(), o["added"][0]["clip"].clone());
    let clip = said.as_str().unwrap().strip_prefix("clip:").unwrap().parse().unwrap();
    s.d.f.call("photo", json!({"op": "edit", "ids": [said], "values": {"exposure": 0.3}}));
    for (name, v) in [("holes", json!({"highlights": -40, "shadows": 30})), ("holes, with midtones", json!({"mid_detail": 30}))] {
        s.d.f.call("photo", json!({"op": "mask", "ids": [said], "part": "linear", "values": v}));
        same_of(name, seq, clip, (w, h))
    }
    // a part of a picture has no rows of its own
    let (w, h) = SIZE;
    let plan = s.plan(w, h);
    let set = e.frames.collect(&plan);
    let drawn = pn_render::render_rows(&pn_gpu::gpu().background, &plan.cut([0, 0, 640, 640]), &e.frames.lookup(&set), fmt::RGBA32F, [0, 0, 640, 640], &mut |_, _| panic!("something is drawn"));
    assert!(drawn.unwrap().is_none());
}
/// A change of a photo that is larger than the window: what is on the screen is there first, in full, and all of it when nothing changes any more.
#[test]
fn what_is_on_the_screen_comes_first() {
    let s = shown("first");
    let pb = &s.d.f.app.engine.playback;
    pb.set_sequence(s.seq.id);
    // (as at 200 %: what is drawn has more pixels than those that are drawn whole)
    let view = (4800, 3200);
    pb.set_view(ViewSettings { w: view.0, h: view.1, ..Default::default() });
    pb.set_seen(Some([0.4, 0.4, 0.2, 0.2]));
    let until = |what: &str, ok: &dyn Fn(&pn_engine::playback::ViewerFrame) -> bool| {
        let t = Instant::now();
        loop {
            if let Some(v) = pb.current().filter(|v| ok(v)) {
                return v;
            }
            assert!(t.elapsed() < Duration::from_secs(30), "{what}");
            std::thread::sleep(Duration::from_micros(300))
        }
    };
    until("the photo never came", &|v| v.complete && v.tex.width() == view.0);
    for k in 0..4 {
        s.edit(json!({"exposure": 0.1 + k as f64 * 0.1}));
        let rev = s.d.f.app.engine.doc.revision();
        let v = until("the change was never seen", &|v| v.rev >= rev);
        let d = v.detail.as_ref().expect("all of it is drawn before something is seen");
        assert!(d.tex.width() < view.0 / 2 && v.tex.width() <= 2400 && !v.complete);
        assert!(d.at[0] <= 0.4 && d.at[0] + d.at[2] >= 0.6 && d.seen[0] <= 0.4 && d.seen[0] + d.seen[2] >= 0.6, "{:?} {:?}", d.at, d.seen);
    }
    let v = until("the whole photo never came", &|v| v.complete && v.tex.width() == view.0);
    assert!(v.detail.is_none());
    // where all of it is looked at all of it is drawn
    pb.set_seen(None);
    s.edit(json!({"exposure": 1.0}));
    let rev = s.d.f.app.engine.doc.revision();
    assert!(until("the change was never seen", &|v| v.rev >= rev).detail.is_none());
    pb.shutdown()
}
