//! fmt-stills: a picture with the colours of BT.709 video is a finished picture. Its codes stand on a timeline as they are in the file, with the display
//! rendering that cameras get switched on, and are those of a movie with the same codes; one of BT.2020 on a BT.2020 timeline. Single pictures and sequences.
//! What is written of them has the same 16 bits.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_gpu::*;
use pn_media::*;
use pn_model::*;
use pn_render::{Need, Plan, Quality, RenderOpts, render_image};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 17 patches of 16×16: greys of 16 bits from 0 to 1.
const W: u32 = 272;
const H: u32 = 16;
fn code(patch: u32) -> u16 {
    (patch * 65535 / 16) as u16
}
fn crc(d: &[u8]) -> u32 {
    !d.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ c >> 1 } else { c >> 1 }))
}
fn chunk(name: &[u8; 4], d: &[u8]) -> Vec<u8> {
    let body = [name.as_slice(), d].concat();
    [(d.len() as u32).to_be_bytes().to_vec(), body.clone(), crc(&body).to_be_bytes().to_vec()].concat()
}
/// A zlib stream of one block that is not compressed (RFC 1950, 1951).
fn stored(d: &[u8]) -> Vec<u8> {
    let (mut a, mut b) = (1u32, 0u32);
    for x in d {
        a = (a + *x as u32) % 65521;
        b = (b + a) % 65521;
    }
    let n = u16::try_from(d.len()).unwrap();
    [vec![0x78, 0x01, 0x01], n.to_le_bytes().to_vec(), (!n).to_le_bytes().to_vec(), d.to_vec(), (b << 16 | a).to_be_bytes().to_vec()].concat()
}
fn png(colour: Vec<u8>) -> Vec<u8> {
    let head = [W.to_be_bytes().as_slice(), &H.to_be_bytes(), &[16, 2, 0, 0, 0]].concat();
    let rows: Vec<u8> = (0..H).flat_map(|_| std::iter::once(0).chain((0..W).flat_map(|x| [code(x / 16); 3]).flat_map(u16::to_be_bytes))).collect();
    [b"\x89PNG\r\n\x1a\n".to_vec(), chunk(b"IHDR", &head), colour, chunk(b"IDAT", &stored(&rows)), chunk(b"IEND", &[])].concat()
}
fn points(primaries: u8, transfer: u8) -> Vec<u8> {
    chunk(b"cICP", &[primaries, transfer, 0, 1])
}
fn profiled(file: &str) -> Vec<u8> {
    let icc = std::fs::read(Path::new("/System/Library/ColorSync/Profiles").join(file)).unwrap();
    chunk(b"iCCP", &[b"profile\0\0".to_vec(), stored(&icc)].concat())
}
struct Kit {
    app: Arc<App>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
impl Kit {
    /// An empty project with the colours that a new one has, and this output.
    fn new(name: &str, output: &str) -> Kit {
        let d = std::env::temp_dir().join(format!("pn-709-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let k = Kit { app: App::new(Engine::new()), d };
        k.ok("color_manage", json!({"op": "set", "values": {"output": output}}));
        assert_eq!(k.app.project().color.drt, "pounce2", "what cameras get");
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        k
    }
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn place(&self, v: Value) -> Arc<MediaItem> {
        let before: Vec<Id> = self.app.project().media.keys().copied().collect();
        self.ok("media_import", v);
        let m = self.app.project().media.values().find(|m| !before.contains(&m.id)).unwrap().clone();
        self.ok("place", json!({"source": {"media": format!("media:{}", m.id), "duration": "2"}, "mode": "append"}));
        m
    }
    /// The patches of a moment.
    fn shown(&self, secs: f64) -> Vec<[f32; 3]> {
        let q = self.app.project().active().unwrap().clone();
        let i = self.app.engine.render_frame(&q, Time::from_secs(secs), &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) }).unwrap();
        patches(&i)
    }
}
fn patches(i: &Image) -> Vec<[f32; 3]> {
    (0..17).map(|k| i.px[(H / 2 * W + k * 16 + 8) as usize]).map(|p| [p[0], p[1], p[2]]).collect()
}
#[track_caller]
fn as_in_the_file(got: &[[f32; 3]], what: &str) {
    // (from white down)
    for (k, p) in got.iter().enumerate().rev() {
        let want = code(k as u32) as f32 / 65535.0;
        // (a picture is of half floats: a quarter of a code of 10 bits)
        assert!(p.iter().all(|v| (v - want).abs() < 2.6e-4), "{what}: code {want:.4} is shown as {p:.4?}");
    }
}
/// The same codes as a movie with the tags 1-1-1 has them: 10 bits of Y'CbCr, video range.
fn movie() -> Vec<[f32; 3]> {
    let mut p = Project::default();
    let video = VideoStream { width: W, height: H, coded_w: W, coded_h: H, par: 1.0, rate: FrameRate::new(25, 1), frames: 100, duration: Time::SECOND * 4, bit_depth: 10, chroma: 444, ..Default::default() };
    let info = MediaInfo { video: vec![video], duration: Time::SECOND * 4, color_space: "rec709".into(), range_hint: -1, ..Default::default() };
    let media = p.add_media(MediaItem { name: "m".into(), path: "/movie".into(), info, ..Default::default() });
    let c = Clip { id: p.new_id(), media, dur: Time::SECOND, ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let s = p.add_sequence(Sequence { width: W, height: H, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() });
    let p = Arc::new(p);
    let plan = Plan::build(&p, p.seq(s).unwrap(), Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) });
    let mut pb = PixelBuffer::new(W, H, fourcc(b"x444")).unwrap();
    for plane in 0..2 {
        pb.map_write(plane, |d, bpr| {
            for (x, y) in (0..H as usize).flat_map(|y| (0..W as usize).map(move |x| (x, y))) {
                let v = (64.0 + 876.0 * code(x as u32 / 16) as f64 / 65535.0).round() as u16;
                match plane {
                    0 => d[y * bpr + x * 2..][..2].copy_from_slice(&(v << 6).to_le_bytes()),
                    _ => (0..2).for_each(|k| d[y * bpr + x * 4 + k * 2..][..2].copy_from_slice(&(512u16 << 6).to_le_bytes())),
                }
            }
        })
        .unwrap()
    }
    let pb = pb.freeze();
    let planes = (0..2).map(|i| pb.texture(i, PixelBuffer::plane_format(pb.format(), i).unwrap()).unwrap()).collect();
    let layout = Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 10 };
    let color = FrameColor { matrix: 1, full_range: false, ..Default::default() };
    let f: FrameRef = Arc::new(VideoFrame { pb, index: 0, pts: Time::ZERO, dur: Time::SECOND, crop: [0.0, 0.0, W as f32, H as f32], layout, color, planes, concealed: false });
    patches(&render_image(&gpu().background, &plan, &move |_: &Need| Some(f.clone())).unwrap().0)
}
#[test]
fn pictures_of_bt_709_are_shown_as_they_are() {
    let k = Kit::new("one", "rec709");
    let mut at = 1.0;
    let movie = movie();
    for (name, colour) in [("cicp", points(1, 1)), ("profile", profiled("ITU-709.icc"))] {
        let f = k.d.join(format!("{name}.png"));
        std::fs::write(&f, png(colour)).unwrap();
        let m = k.place(json!({"paths": [f]}));
        let got = k.shown(at);
        as_in_the_file(&got, name);
        assert_eq!(m.info.color_space, "rec709", "{}", m.info.color_reason);
        // beside a movie of the same codes (which were rounded to 10 bits)
        for (a, b) in got.iter().zip(&movie) {
            assert!((0..3).all(|i| (a[i] - b[i]).abs() < 0.5 / 876.0 + 2.6e-4), "{name}: {a:.4?}, of a movie {b:.4?}");
        }
        at += 2.0;
    }
    // a sequence, as ffmpeg writes the frames of such a movie
    let d = k.d.join("run");
    std::fs::create_dir_all(&d).unwrap();
    (1..=50).for_each(|i| std::fs::write(d.join(format!("f.{i:04}.png")), png(points(1, 1))).unwrap());
    let m = k.place(json!({"paths": [d], "as_sequence": true, "rate": "25"}));
    as_in_the_file(&k.shown(at), "a sequence");
    assert_eq!(m.info.color_space, "rec709", "{}", m.info.color_reason);
}
#[test]
fn pictures_of_bt_2020_are_shown_as_they_are() {
    let k = Kit::new("wide", "rec2020");
    let mut at = 1.0;
    for (name, colour) in [("cicp", points(9, 14)), ("profile", profiled("ITU-2020.icc"))] {
        let f = k.d.join(format!("{name}.png"));
        std::fs::write(&f, png(colour)).unwrap();
        let m = k.place(json!({"paths": [f]}));
        as_in_the_file(&k.shown(at), name);
        assert_eq!(m.info.color_space, "rec2020", "{}", m.info.color_reason);
        at += 2.0;
    }
}
/// From file to file: the 16 bits of every code, with the same display rendering on.
#[test]
fn what_is_written_of_them_has_the_same_codes() {
    for (space, points, profile) in [("rec709", points(1, 1), "ITU-709.icc"), ("rec2020", points(9, 14), "ITU-2020.icc")] {
        let k = Kit::new(&format!("files-{space}"), space);
        let mut at = 1.0;
        for (name, colour) in [("cicp", points), ("profile", profiled(profile))] {
            let f = k.d.join(format!("{name}.png"));
            std::fs::write(&f, png(colour)).unwrap();
            k.place(json!({"paths": [f]}));
            for ext in ["png", "tif"] {
                let o = k.d.join(format!("{name}-out.{ext}"));
                k.ok("frame_save", json!({"op": "frame", "at": [format!("{at}s")], "path": o}));
                let i = load_image(&o).unwrap();
                assert_eq!((i.w, i.h, i.color_space.as_str()), (W, H, space), "{}", o.display());
                for (n, p) in patches(&i).iter().enumerate().rev() {
                    assert_eq!(p.map(|v| (v * 65535.0).round() as u16), [code(n as u32); 3], "{space} {name} {ext}, patch {n}");
                }
            }
            at += 2.0;
        }
    }
}
