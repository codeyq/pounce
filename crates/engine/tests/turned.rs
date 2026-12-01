//! Files that say that they are turned or mirrored (vertical footage of phones and drones), with a proxy: whatever stands in for the file, and however it
//! was made, the picture is the one without it, in the viewer, in pictures of the browser, and in files that are written with proxies.
//! Software encoders and pictures only; without ffmpeg there is nothing to test with.
use pn_base::*;
use pn_engine::export::{ExportSettings, Kind};
use pn_engine::playback::ViewSettings;
use pn_engine::thumbs::Prio;
use pn_engine::{Engine, analysis};
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
const COLORS: [[f32; 3]; 4] = [[0.8, 0.1, 0.1], [0.1, 0.8, 0.1], [0.1, 0.1, 0.8], [0.6, 0.6, 0.6]];

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn ffmpeg(args: &[&str], to: &Path) -> Option<()> {
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).args(["-threads", "2"]).args(["-f", "mov"]).arg(to).status().ok()?.success();
    assert!(ok, "ffmpeg {args:?}");
    Some(())
}
const TAGS: &str = "setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv";
const CODEC: [&str; 6] = ["-c:v", "prores_ks", "-profile:v", "3", "-color_range", "tv"];
/// Four flat quarters, as they are stored.
fn quarters(to: &Path, w: usize, h: usize) -> Option<()> {
    let raw = to.with_extension("yuv");
    let code = |c: [f32; 3]| {
        let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        [64.0 + 876.0 * y, 512.0 + 896.0 * (c[2] - y) / 1.8556, 512.0 + 896.0 * (c[0] - y) / 1.5748].map(|v| v.round() as u16)
    };
    let mut planes: [Vec<u16>; 3] = Default::default();
    for y in 0..h {
        for x in 0..w {
            let c = code(COLORS[(y >= h / 2) as usize * 2 + (x >= w / 2) as usize]);
            planes[0].push(c[0]);
            if x % 2 == 0 {
                planes[1].push(c[1]);
                planes[2].push(c[2]);
            }
        }
    }
    let frame: Vec<u8> = planes.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(&raw, frame.repeat(5)).unwrap();
    let (size, input) = (format!("{w}x{h}"), raw.to_string_lossy().into_owned());
    let mut a = vec!["-f", "rawvideo", "-pix_fmt", "yuv422p10le", "-s", &size, "-r", "25", "-color_range", "tv", "-i", &input, "-vf", TAGS];
    a.extend(CODEC);
    ffmpeg(&a, to)
}
/// The same pictures in a file that says that they are to be turned, or mirrored.
fn flagged(from: &Path, to: &Path, turn: &str, mirror: bool) -> Option<()> {
    let input = from.to_string_lossy().into_owned();
    let mut a = vec!["-display_rotation", turn];
    if mirror {
        a.push("-display_hflip");
    }
    a.extend(["-i", &input, "-c", "copy"]);
    ffmpeg(&a, to)
}
/// Centres of the quarters of a picture.
fn seen(i: &Image) -> [[f32; 3]; 4] {
    let (w, h) = (i.w as usize, i.h as usize);
    [(1, 1), (3, 1), (1, 3), (3, 3)].map(|(x, y)| {
        let p = i.px[(h * y / 4) * w + w * x / 4];
        [p[0], p[1], p[2]]
    })
}
fn alike(a: &[[f32; 3]; 4], b: &[[f32; 3]; 4], by: f32) -> bool {
    a.iter().flatten().zip(b.iter().flatten()).all(|(x, y)| (x - y).abs() <= by)
}
/// A timeline as large as the item, with the item on it.
fn project(m: &MediaItem) -> Project {
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let m = MediaItem { color_space_override: "rec709-g24".into(), ..m.clone() };
    let v = m.info.video[0].clone();
    let id = p.add_media(m);
    let c = Clip { id: p.new_id(), media: id, dur: R.from_frame(5), name: "c".into(), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { rate: R, width: v.width, height: v.height, video: vec![Arc::new(t)], ..Default::default() });
    p
}
/// What `media_proxy op=generate` renders, as a movie of a software encoder: the exporter's own picture, with its settings.
fn made_here(e: &Arc<Engine>, p: &Project, m: &MediaItem, dir: &Path) -> PathBuf {
    let v = &m.info.video[0];
    let (proj, seq) = analysis::media_timeline(p, m, 0);
    let png = dir.join("made.png");
    let set = ExportSettings { kind: Kind::Still, image_format: ImageFormat::Png16, height: v.height / 2, raw: true, full_range: v.tags.full_range, ..Default::default() };
    let id = e.exporter.add_snapshot(proj, seq, &png, set, true).unwrap();
    let st = e.exporter.wait(id, Duration::from_secs(60)).unwrap();
    assert!(st.error.is_empty(), "{}", st.error);
    let (to, input) = (dir.join("made.mov"), png.to_string_lossy().into_owned());
    let mut a = vec!["-loop", "1", "-r", "25", "-i", &input, "-frames:v", "5"];
    let f = format!("scale=out_color_matrix=bt709:out_range=tv:flags=neighbor,format=yuv422p10le,{TAGS}");
    a.extend(["-vf", &f]);
    a.extend(CODEC);
    ffmpeg(&a, &to).unwrap();
    to
}
struct Shown {
    frame: [[f32; 3]; 4],
    viewer: [[f32; 3]; 4],
    card: [[f32; 3]; 4],
    strip: [[f32; 3]; 4],
    draft: [[f32; 3]; 4],
    /// The picture of something that moves while it is hovered.
    hover: [[f32; 3]; 4],
    file: [[f32; 3]; 4],
}
/// The same moment everywhere that it is seen. `proxy`: the viewer and the file use proxies.
fn everywhere(e: &Arc<Engine>, dir: &Path, proxy: bool) -> Shown {
    let p = e.doc.snapshot();
    let q = p.active().unwrap().clone();
    let (w, h) = (q.width, q.height);
    let frame = e.render_frame(&q, Time::ZERO, &RenderOpts { proxy, quality: Quality::High, ..RenderOpts::new(w, h) }).unwrap();
    // the viewer
    let pb = &e.playback;
    pb.set_view(ViewSettings { w, h, proxy, quality: Quality::High, ..ViewSettings::default() });
    pb.seek(R.from_frame(1), false);
    pb.seek(R.from_frame(0), false);
    let t = Instant::now();
    let viewer = loop {
        if let Some(f) = pb.current().filter(|f| f.frame == 0 && (f.tex.width(), f.tex.height()) == (w, h) && f.complete) {
            let one = f.serial;
            std::thread::sleep(Duration::from_millis(120));
            if pb.current().is_some_and(|f| f.serial == one) {
                break pn_render::output::read_image(&pn_gpu::gpu().main, &f.tex, &f.out_space).unwrap();
            }
        }
        assert!(t.elapsed() < Duration::from_secs(60), "the picture never came: {:?}", pb.error());
        std::thread::sleep(Duration::from_millis(4));
    };
    // a card, and a picture of the timeline
    let m = p.media.values().next().unwrap().clone();
    let picture = |get: &dyn Fn() -> Option<pn_gpu::Tex>| {
        let t = Instant::now();
        loop {
            if let Some(x) = get() {
                return pn_render::output::read_image(&pn_gpu::gpu().background, &x, "srgb").unwrap();
            }
            assert!(t.elapsed() < Duration::from_secs(60), "no picture");
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    let card = picture(&|| e.thumbs.media(&p, &m, None, Time::ZERO, 72, Prio::Pointer));
    // (each of them by itself: small pictures are kept)
    e.thumbs.clear();
    let key = hash64(m.proxy_path.as_bytes(), m.info.fingerprint ^ u64::from(proxy));
    let strip = picture(&|| e.thumbs.timeline(key, &p, &q, Time::ZERO, None, 72, Prio::Pointer));
    e.thumbs.clear();
    let draft = picture(&|| {
        let (p, q) = (p.clone(), q.clone());
        e.thumbs.draft(key ^ 1, 72, Prio::Pointer, move || Ok((p, q, Time::ZERO, None)))
    });
    e.thumbs.clear();
    let hover = picture(&|| {
        let (p, q) = (p.clone(), q.clone());
        e.thumbs.moving(key ^ 2, 72, move || Ok((p, q, Time::ZERO, None)));
        e.thumbs.moved(key ^ 2)
    });
    // a file
    let to = dir.join(format!("out-{proxy}.png"));
    let set = ExportSettings { kind: Kind::Still, image_format: ImageFormat::Png16, use_proxies: proxy, ..Default::default() };
    let _ = std::fs::remove_file(&to);
    let id = e.exporter.add(0, &to.to_string_lossy(), set, Some((Time::ZERO, R.from_frame(1)))).unwrap();
    let st = e.exporter.wait(id, Duration::from_secs(60)).unwrap();
    assert!(st.error.is_empty(), "{}", st.error);
    let file = pn_media::load_image(Path::new(&st.path)).unwrap();
    Shown { frame: seen(&frame), viewer: seen(&viewer), card: seen(&card), strip: seen(&strip), draft: seen(&draft), hover: seen(&hover), file: seen(&file) }
}
#[test]
fn a_proxy_is_turned_like_the_file_it_stands_for() {
    let dir = Dir(PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("turned-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    std::fs::create_dir_all(&dir.0).unwrap();
    let _home = pn_base::Home::new();
    let (large, small) = (dir.0.join("large.mov"), dir.0.join("small.mov"));
    if quarters(&large, 128, 64).is_none() {
        return;
    }
    quarters(&small, 64, 32).unwrap();
    let mut flags = vec![];
    let mut bad: Vec<String> = vec![];
    for (turn, mirror) in [("0", false), ("90", false), ("180", false), ("270", false), ("0", true), ("90", true), ("180", true), ("270", true)] {
        let d = dir.0.join(format!("{turn}-{mirror}"));
        std::fs::create_dir_all(&d).unwrap();
        let (file, lrf, bare_lrf, bare) = (d.join("C1.mov"), d.join("C1.LRF"), d.join("C2.LRF"), d.join("C1-stored.mov"));
        flagged(&large, &file, turn, mirror).unwrap();
        flagged(&small, &lrf, turn, mirror).unwrap();
        std::fs::copy(&small, &bare_lrf).unwrap();
        std::fs::copy(&small, &bare).unwrap();
        let m = MediaItem { proxy_path: String::new(), ..pn_engine::import::item(&file).unwrap() };
        let v = m.info.video[0].clone();
        flags.push((v.rotation, v.mirrored));
        let name = format!("turned by {}{}", v.rotation, if v.mirrored { ", mirrored" } else { "" });
        let start = |m: &MediaItem| {
            let e = Engine::with(Document::new(project(m)));
            e.sound.set_silent();
            e
        };
        let e = start(&m);
        let own = everywhere(&e, &d, false);
        for (what, x) in [("viewer", &own.viewer), ("card", &own.card), ("strip", &own.strip), ("draft", &own.draft), ("hover", &own.hover), ("file", &own.file)] {
            if !alike(x, &own.frame, 0.06) {
                bad.push(format!("{name}, without a proxy: the {what} is {x:?}, the frame {:?}", own.frame));
            }
        }
        let made = made_here(&e, &e.doc.snapshot(), e.doc.snapshot().media.values().next().unwrap(), &d);
        // an optimised copy stands in as a proxy does
        let q = e.doc.snapshot().active().unwrap().clone();
        pn_render::optimised::set([(m.info.fingerprint, made.to_string_lossy().into_owned())].into());
        let o = RenderOpts { optimised: true, quality: Quality::High, ..RenderOpts::new(q.width, q.height) };
        let got = seen(&e.render_frame(&q, Time::ZERO, &o).unwrap());
        pn_render::optimised::set(Default::default());
        if !alike(&got, &own.frame, 0.04) {
            bad.push(format!("{name}, optimised: the frame is {got:?} instead of {:?}", own.frame));
        }
        let sideways = v.rotation % 180 == 90;
        let mut kinds = vec![("made here", made), ("a camera's, with the flag", lrf), ("a camera's, without", bare_lrf)];
        if sideways {
            kinds.push(("stored like the file, without the flag", bare));
        }
        for (kind, proxy) in kinds {
            let e = start(&MediaItem { proxy_path: proxy.to_string_lossy().into_owned(), ..m.clone() });
            for on in [false, true] {
                let x = everywhere(&e, &d, on);
                for (what, got, want) in [("frame", x.frame, own.frame), ("viewer", x.viewer, own.viewer), ("card", x.card, own.card), ("strip", x.strip, own.strip), ("draft", x.draft, own.draft), ("hover", x.hover, own.hover), ("file", x.file, own.file)] {
                    if !alike(&got, &want, 0.04) {
                        bad.push(format!("{name}, proxy {kind}, proxies {}: the {what} is {got:?} instead of {want:?}", if on { "on" } else { "off" }));
                    }
                }
            }
            e.exporter.shutdown(Duration::from_secs(20));
        }
        e.exporter.shutdown(Duration::from_secs(20));
    }
    flags.sort();
    assert_eq!(flags, [(0, false), (0, true), (90, false), (90, true), (180, false), (180, true), (270, false), (270, true)]);
    assert!(bad.is_empty(), "{} pictures are turned another way:\n{}", bad.len(), bad.join("\n"));
}
