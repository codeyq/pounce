//! Looking at frames: sheets whose tiles are the single frames, their labels, scopes and pages; pictures that are compared, from wherever they come;
//! and that there are no numbers of a picture that is not there. Pictures come from generators and from PNG files: nothing is encoded.
use pn_base::*;
use pn_commands::{App, Ctx, difference};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/look").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
/// Smooth colours with a pattern: neither flat nor made of codes, so that rounding with noise shows.
fn picture(w: u32, h: u32, k: f32) -> Image {
    let px = (0..w * h).map(|i| {
        let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
        [0.1 + 0.7 * x, 0.2 + 0.5 * y * k, 0.3 + 0.3 * (x * 9.0 * k).sin() * (y * 7.0).cos(), 1.0]
    });
    Image { w, h, px: px.collect(), color_space: "rec709".into() }
}
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    /// Two generators with grades, then pictures of two shapes.
    clips: Vec<Id>,
    media: Vec<Id>,
}
impl Kit {
    fn new(name: &str) -> Kit {
        let dir = scratch(name);
        let mut p = Project { next_id: 1000, name: "Look 看".into(), ..Default::default() };
        let seq = Sequence { name: "Film 片".into(), width: 640, height: 360, rate: FrameRate::new(25, 1), ..Default::default() };
        p.active_sequence = p.add_sequence(seq);
        let kit = Kit { app: App::new(Engine::with(Document::new(p))), dir, clips: vec![], media: vec![] };
        kit.filled()
    }
    fn filled(mut self) -> Kit {
        for (i, (w, h)) in [(640u32, 360u32), (200, 320)].into_iter().enumerate() {
            let f = self.dir.join(format!("shot {i}.png"));
            pn_media::save_image(&f, &picture(w, h, 1.0 + i as f32), ImageFormat::Png16, 1.0).unwrap();
            let o = self.ok("media_import", json!({"paths": [f]}));
            self.media.push(pn_commands::parse_id(o["imported"][0]["id"].as_str().unwrap()).unwrap());
        }
        let media = self.media.clone();
        let r = self.app.engine.doc.edit("clips", "", |p: &mut Project| -> Result<Vec<Id>> {
            let sid = p.active_sequence;
            let mut clips = vec![];
            let mut at = Time::ZERO;
            for k in 0..4 {
                let id = p.new_id();
                let mut c = Clip { id, start: at, dur: Time::SECOND, name: format!("c{k} 片段"), ..Default::default() };
                match k {
                    0 | 1 => {
                        c.kind = ClipKind::Generator;
                        c.generator = ["four_color_gradient", "smpte_bars"][k].into();
                        if schemas::generator(&c.generator).is_none() {
                            c.generator = "smpte_bars".into()
                        }
                        let mut node = Node { id: 7 + k as Id, inputs: vec![0], ..Default::default() };
                        node.params.set_json(schemas::node(), "exposure", &json!(0.3 + k as f64 / 5.0), None).unwrap();
                        c.grade = Some(Arc::new(Grade { nodes: vec![node], output: 7 + k as Id, ..Default::default() }));
                    }
                    _ => {
                        c.media = media[k - 2];
                    }
                }
                at += Time::SECOND;
                clips.push(id);
                let tid = p.new_id();
                let s = p.seq_mut(sid)?;
                if s.video.is_empty() {
                    s.video.push(Arc::new(Track { id: tid, ..Default::default() }))
                }
                Arc::make_mut(&mut s.video[0]).clips.push(Arc::new(c));
            }
            Ok(clips)
        });
        self.clips = r.unwrap();
        self
    }
    fn run(&self, tool: &str, a: Value) -> Result<pn_commands::Out> {
        pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, a))
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.run(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn no(&self, tool: &str, a: Value) -> String {
        match self.run(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was accepted: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    /// The codes of a picture, and the result.
    fn look(&self, a: Value) -> (Codes, Value) {
        let mut a = a;
        a["format"] = json!("png");
        let mut o = self.run("frame_get", a.clone()).unwrap_or_else(|e| panic!("frame_get {a}: {e:#}"));
        assert_eq!(o.images.len(), 1, "{}", o.json);
        (self.codes(&o.images.pop().unwrap().bytes), o.json)
    }
    fn codes(&self, png: &[u8]) -> Codes {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let f = self.dir.join(format!("codes-{}.png", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::write(&f, png).unwrap();
        let i = pn_media::load_image(&f).unwrap();
        std::fs::remove_file(&f).unwrap();
        Codes::of(&i, 255.0)
    }
    fn clip(&self, k: usize) -> String {
        format!("clip:{}", self.clips[k])
    }
    fn media(&self, k: usize) -> String {
        format!("media:{}", self.media[k])
    }
    /// The file behind the clip is gone, as a person would take it away.
    fn lose(&self, k: usize) {
        let p = self.app.project();
        std::fs::remove_file(&p.media[&self.media[k]].path).unwrap();
        let id = self.media[k];
        self.app
            .engine
            .doc
            .edit("offline", "", |p: &mut Project| -> Result<()> {
                p.media_mut(id)?.offline = true;
                Ok(())
            })
            .unwrap();
    }
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
#[derive(Clone, PartialEq)]
struct Codes {
    w: usize,
    h: usize,
    px: Vec<[u16; 3]>,
}
impl Codes {
    fn of(i: &Image, max: f32) -> Codes {
        Codes { w: i.w as usize, h: i.h as usize, px: i.px.iter().map(|p| std::array::from_fn(|c| (p[c] * max).round() as u16)).collect() }
    }
    fn part(&self, b: &Value) -> Codes {
        let [x, y, w, h] = std::array::from_fn(|k| b[k].as_u64().unwrap_or_else(|| panic!("no box: {b}")) as usize);
        assert!(x + w <= self.w && y + h <= self.h, "{b} in {}x{}", self.w, self.h);
        Codes { w, h, px: (y..y + h).flat_map(|r| self.px[r * self.w + x..r * self.w + x + w].iter().copied()).collect() }
    }
    fn rgb(&self) -> Vec<u8> {
        self.px.iter().flatten().map(|v| *v as u8).collect()
    }
    /// Pixels that are not the ground.
    fn drawn(&self) -> usize {
        self.px.iter().filter(|p| p.iter().any(|v| *v > 60)).count()
    }
    #[track_caller]
    fn same(&self, o: &Codes, say: &str) {
        assert_eq!((self.w, self.h), (o.w, o.h), "{say}");
        let off: Vec<_> = self
            .px
            .iter()
            .zip(&o.px)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, (a, b))| (i % self.w, i / self.w, *a, *b))
            .collect();
        assert!(off.is_empty(), "{say}: {} pixels of {} differ, e.g. {:?}", off.len(), self.px.len(), &off[..off.len().min(3)]);
    }
}
#[test]
fn tiles_are_the_single_frames() {
    let k = Kit::new("tiles");
    let at = ["0.2s", "1.4s", "2.5s", "3.5s", "0.7s"];
    for (cols, scopes, width) in
        [(None, false, 960), (Some(3), true, 1000), (Some(1), false, 320), (Some(5), false, 1278), (Some(2), true, 777)]
    {
        let mut a = json!({"op": "grid", "at": at, "width": width, "scopes": scopes});
        if let Some(c) = cols {
            a["cols"] = json!(c)
        }
        let (sheet, o) = k.look(a.clone());
        assert_eq!((o["size"][0].as_u64(), o["size"][1].as_u64()), (Some(sheet.w as u64), Some(sheet.h as u64)));
        let frames = o["frames"].as_array().unwrap();
        assert_eq!(frames.len(), 5);
        for (t, f) in at.iter().zip(frames) {
            let say = format!("{a} {t}: {f}");
            let (one, _) = k.look(json!({"op": "frame", "at": [t], "width": f["box"][2]}));
            sheet.part(&f["box"]).same(&one, &say);
            // a label stands below, and scopes when they are asked for
            let [x, y, w, h] = std::array::from_fn(|i| f["box"][i].as_u64().unwrap());
            let label = (w / 16).clamp(14, 44);
            assert!(sheet.part(&json!([x, y + h, w, label])).drawn() > 30, "{say}: no label");
            if scopes {
                assert!(sheet.part(&json!([x, y + h + label, w, w * 9 / 40])).drawn() > 200, "{say}: no scopes");
            }
        }
    }
    // evenly over a clip, and every so often
    let (sheet, o) = k.look(json!({"op": "contact_sheet", "clip": k.clip(0), "count": 4, "width": 640}));
    let tcs: Vec<f64> = o["frames"].as_array().unwrap().iter().map(|f| f["at"]["s"].as_f64().unwrap()).collect();
    assert_eq!(tcs, [0.12, 0.36, 0.6, 0.84], "{o}");
    for f in o["frames"].as_array().unwrap() {
        let (one, _) = k.look(json!({"op": "frame", "at": [format!("{}f", f["at"]["f"])], "width": f["box"][2]}));
        sheet.part(&f["box"]).same(&one, &f.to_string());
    }
    let (_, o) = k.look(json!({"op": "contact_sheet", "every": "0.5s", "from": "1s", "to": "3.1s"}));
    let tcs: Vec<f64> = o["frames"].as_array().unwrap().iter().map(|f| f["at"]["s"].as_f64().unwrap()).collect();
    assert_eq!(tcs, [1.0, 1.48, 2.0, 2.48, 3.0], "{o}");
    // pairs: ungraded, graded
    let (sheet, o) = k.look(json!({"op": "before_after", "clips": [k.clip(0), k.clip(1)], "width": 640, "scopes": true}));
    for f in o["frames"].as_array().unwrap() {
        let at = [format!("{}f", f["at"]["f"])];
        for (b, bypass) in [("box", false), ("before_box", true)] {
            let (one, _) = k.look(json!({"op": "frame", "at": at, "width": f[b][2], "bypass_grades": bypass}));
            sheet.part(&f[b]).same(&one, &format!("{b} {f}"));
        }
        assert!(sheet.part(&f["box"]) != sheet.part(&f["before_box"]), "the grade shows");
    }
    // what is written has sixteen bits, and is the single frame as well
    let (f, g) = (k.dir.join("sheet.png"), k.dir.join("one.png"));
    let o = k.ok("frame_save", json!({"op": "grid", "at": at, "width": 960, "path": f, "scopes": true}));
    let sheet = Codes::of(&pn_media::load_image(&f).unwrap(), 65535.0);
    for (t, f) in at.iter().zip(o["frames"].as_array().unwrap()) {
        k.ok("frame_save", json!({"op": "grid", "at": [t], "width": f["box"][2], "path": g, "overwrite": true}));
        sheet.part(&f["box"]).same(&Codes::of(&pn_media::load_image(&g).unwrap(), 65535.0), t);
    }
}
#[test]
fn tiles_of_media_are_the_single_frames() {
    let k = Kit::new("media");
    let ids = [k.media(0), k.media(1)];
    let (sheet, o) = k.look(json!({"op": "media", "ids": ids, "width": 800, "scopes": true}));
    assert_eq!(o["tiles"].as_array().unwrap().len(), 2);
    for (t, id) in o["tiles"].as_array().unwrap().iter().zip(&ids) {
        let b = if t["picture"].is_null() { &t["box"] } else { &t["picture"] };
        let (one, _) = k.look(json!({"op": "media", "ids": [id], "width": b[2]}));
        sheet.part(b).same(&one, &t.to_string());
        assert_eq!(t["media"], json!(id));
    }
    // one of them over time, in three ways
    for a in [
        json!({"op": "media", "ids": [ids[0]], "at": [0, 0.04, 0.08]}),
        json!({"op": "contact_sheet", "ids": [ids[0]], "count": 3, "to": 0.12}),
    ] {
        let (_, o) = k.look(a);
        assert_eq!(o["tiles"].as_array().unwrap().len(), 3, "{o}");
    }
    assert!(k.no("frame_get", json!({"op": "media", "ids": ids, "at": [0, 1, 2]})).contains("one for all, or one for each"));
    assert!(k.no("frame_get", json!({"op": "contact_sheet", "ids": ids})).contains("one media item"));
    let f = k.dir.join("media.png");
    let o = k.ok("frame_save", json!({"op": "media", "ids": ids, "path": f, "width": 400}));
    assert!(f.exists() && o["tiles"][1]["name"] == "shot 1.png", "{o}");
}
/// Every picture of a page has the codes of the single frame, and the system draws the page as the colours they mean.
#[test]
fn pages_hold_the_single_frames() {
    let k = Kit::new("pages");
    let f = k.dir.join("film.pdf");
    let o = k.ok("frame_save", json!({"op": "contact_sheet", "every": "0.2s", "cols": 5, "width": 1000, "scopes": true, "path": f}));
    let frames = o["frames"].as_array().unwrap();
    assert_eq!((frames.len(), o["tile_size"][0].as_u64()), (20, Some(200)), "{o}");
    let pdf = std::fs::read(&f).unwrap();
    let pictures = images_of(&pdf);
    // a picture and its scopes
    assert_eq!(pictures.len(), 40);
    for (t, f) in frames.iter().enumerate() {
        let (one, _) = k.look(json!({"op": "frame", "at": [format!("{}f", f["at"]["f"])], "width": 200}));
        let (w, h, stream) = &pictures[2 * t];
        assert_eq!((*w, *h), (one.w, one.h), "{f}");
        // the stream of other pixels is another stream
        assert!(*stream == pn_media::zlib(&one.rgb()), "tile {t} is not the single frame: {f}");
        let (w, h, _) = &pictures[2 * t + 1];
        assert_eq!((*w, *h), (200, 45));
    }
    let text = pn_interchange::report::pdf::text_of(&pdf);
    let all = text.concat();
    assert!(all.contains("Film ") && all.contains('片') && all.contains("20 pictures, 640x360, 25 fps"), "{all}");
    for (i, f) in frames.iter().enumerate() {
        assert!(all.contains(&format!("{} {}\n", i + 1, f["at"]["tc"].as_str().unwrap())), "{f}: {all}");
    }
    // the system reads it: so many pages, and the colours of the first tile
    let info = pn_media::probe(&f).unwrap();
    assert_eq!(info.meta.get("pages").map_or(1, |p| p.parse::<usize>().unwrap()), text.len(), "{:?}", info.meta);
    let page = pn_media::load_image(&f).unwrap();
    let place = place_of(&pdf, "/P0 Do");
    let scale = page.w as f64 / 841.89;
    assert!((page.h as f64 / 595.28 / scale - 1.0).abs() < 0.01, "{}x{}", page.w, page.h);
    let one = pn_media::load_image(&{
        let g = k.dir.join("first.png");
        std::fs::write(
            &g,
            &k.run("frame_get", json!({"op": "frame", "at": ["0f"], "width": 200, "format": "png"})).unwrap().images[0].bytes,
        )
        .unwrap();
        g
    })
    .unwrap();
    let (a, b) = (pn_color::space("rec709"), pn_color::space(&page.color_space));
    let mut worst = 0f64;
    for (u, v) in [(0.2, 0.3), (0.5, 0.5), (0.8, 0.6), (0.35, 0.8)] {
        let mean = |i: &Image, x: f64, y: f64| -> [f64; 3] {
            let mut s = [0f64; 3];
            for (dx, dy) in (0..9).map(|k| (k % 3 - 1, k / 3 - 1)) {
                let p = i.px[((y as i64 + dy) * i.w as i64 + x as i64 + dx) as usize];
                (0..3).for_each(|c| s[c] += p[c] as f64 / 9.0)
            }
            s
        };
        let got = mean(&page, (place[0] + u * place[2]) * scale, (595.28 - place[1] - (1.0 - v) * place[3]) * scale);
        let want = a.convert(b, mean(&one, u * one.w as f64, v * one.h as f64));
        (0..3).for_each(|c| worst = worst.max((got[c] - want[c]).abs()))
    }
    assert!(worst < 0.02, "the page is {worst:.4} off the frame");
    // one frame, and media: pages too
    let g = k.dir.join("one.pdf");
    k.ok("frame_save", json!({"op": "frame", "clip": k.clip(0), "path": g}));
    assert_eq!(images_of(&std::fs::read(&g).unwrap()).len(), 1);
    let g = k.dir.join("media.pdf");
    k.ok("frame_save", json!({"op": "media", "ids": [k.media(0), k.media(1)], "path": g}));
    let b = std::fs::read(&g).unwrap();
    assert!(images_of(&b).len() == 2 && pn_interchange::report::pdf::text_of(&b)[0].contains("shot 1.png"));
    // the same sheet is the same file
    let o2 = k.dir.join("again.pdf");
    k.ok("frame_save", json!({"op": "contact_sheet", "every": "0.2s", "cols": 5, "width": 1000, "scopes": true, "path": o2}));
    assert!(std::fs::read(&o2).unwrap() == pdf);
    assert!(k.no("frame_save", json!({"op": "contact_sheet", "path": f})).contains("overwrite"));
}
/// HDR has no place on a page: white is the paper white of 203 nits, and it is said.
#[test]
fn pages_of_hdr_are_srgb() {
    let k = Kit::new("hdr");
    k.ok("color_manage", json!({"op": "set", "values": {"output": "pq"}}));
    let f = k.dir.join("hdr.pdf");
    let o = k.ok("frame_save", json!({"op": "grid", "at": ["0.5s", "1.5s"], "width": 400, "scopes": true, "path": f}));
    assert!(o["colors"].as_str().is_some_and(|c| c.contains("203 nits")), "{o}");
    let pic = &images_of(&std::fs::read(&f).unwrap())[0];
    let (one, _) = k.look(json!({"op": "frame", "at": ["0.5s"], "width": 200}));
    assert!(pic.2 != pn_media::zlib(&one.rgb()), "PQ codes would be a dull picture");
    // on a picture they stay what they are, with labels no brighter than paper
    let (sheet, o) = k.look(json!({"op": "grid", "at": ["0.5s", "1.5s"], "width": 400, "scopes": true}));
    sheet.part(&o["frames"][0]["box"]).same(&one, "pq");
    let label = sheet.part(&json!([0, 113, 200, 14]));
    let top = label.px.iter().flatten().max().unwrap();
    assert!((100..=149).contains(top), "203 nits are code 148 of 255: {top}");
}
fn images_of(pdf: &[u8]) -> Vec<(usize, usize, Vec<u8>)> {
    let find = |from: usize, what: &[u8]| pdf[from..].windows(what.len()).position(|w| w == what).map(|i| from + i);
    let (mut at, mut out) = (0, vec![]);
    while let Some(i) = find(at, b"/Subtype /Image ") {
        let s = find(i, b"stream\n").unwrap();
        let head = String::from_utf8_lossy(&pdf[i..s]).to_string();
        let num =
            |k: &str| head.split(k).nth(1).unwrap().trim().split(|c: char| !c.is_ascii_digit()).next().unwrap().parse::<usize>().unwrap();
        let (w, h, n) = (num("/Width "), num("/Height "), num("/Length "));
        out.push((w, h, pdf[s + 7..s + 7 + n].to_vec()));
        at = s + 7 + n;
    }
    out
}
/// x, y, w, h in points from the lower left.
fn place_of(pdf: &[u8], name: &str) -> [f64; 4] {
    let s: String = pdf.iter().map(|c| *c as char).collect();
    let line = s.lines().find(|l| l.contains(name) && l.contains(" cm ")).unwrap();
    let v: Vec<f64> = line.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    [v[4], v[5], v[0], v[3]]
}
#[test]
fn scopes_of_a_tile_are_those_of_its_picture() {
    let k = Kit::new("scopes");
    // the strip of a file is the strip of the single frame
    let (sheet, o) = k.look(json!({"op": "grid", "at": ["0.2s", "1.4s"], "width": 800, "scopes": true}));
    for f in o["frames"].as_array().unwrap() {
        let (one, p) = k.look(json!({"op": "frame", "at": [format!("{}f", f["at"]["f"])], "width": 400, "scopes": true}));
        assert_eq!((one.w as u64, one.h as u64, &p["frames"][0]["box"]), (400, 226 + 90, &json!([0, 0, 400, 226])), "{p}");
        let [x, y, w, h] = std::array::from_fn(|i| f["box"][i].as_u64().unwrap());
        let label = 25;
        sheet.part(&json!([x, y + h + label, w, 90])).same(&one.part(&json!([0, h, w, 90])), &f.to_string());
    }
    // other pictures, other scopes
    let [a, b] = std::array::from_fn(|i| &o["frames"][i]["box"]);
    let strip = |b: &Value| sheet.part(&json!([b[0], b[1].as_u64().unwrap() + b[3].as_u64().unwrap() + 25, 400, 90]));
    assert!(strip(a) != strip(b));
    assert!(k.no("frame_get", json!({"op": "grid", "at": ["0s", "1s"], "width": 160, "scopes": true})).contains("too small for scopes"));
}
/// A picture that is not there has no numbers and no scopes, and says why; nothing is compared with it.
#[test]
fn there_are_no_numbers_of_no_picture() {
    let k = Kit::new("missing");
    let still = k.ok("still", json!({"op": "grab", "clip": k.clip(2)}));
    let (whole, _) = k.look(json!({"op": "grid", "clips": [k.clip(2), k.clip(3)], "scopes": true, "width": 640}));
    k.lose(0);
    let (sheet, o) = k.look(json!({"op": "grid", "clips": [k.clip(2), k.clip(3)], "scopes": true, "stats": true, "width": 640}));
    let f = o["frames"].as_array().unwrap();
    assert_eq!(
        (f[0]["no_picture"][0]["fault"].as_str(), f[0]["no_picture"][0]["clip"].as_str()),
        (Some("missing"), Some(k.clip(2).as_str())),
        "{o}"
    );
    assert!(f[0]["stats"].is_null() && f[1]["stats"]["luma"].is_object() && f[1]["no_picture"].is_null(), "{o}");
    assert!(o["warnings"][0].as_str().is_some_and(|w| w.contains("no picture") && w.contains(&k.clip(2))), "{o}");
    // where its scopes were there is a word and nothing else
    let below = |s: &Codes, b: &Value| s.part(&json!([b[0], b[1].as_u64().unwrap() + b[3].as_u64().unwrap() + 20, 320, 72]));
    let (gone, stays) = (below(&sheet, &f[0]["box"]), below(&sheet, &f[1]["box"]));
    assert!(
        gone.drawn() > 20 && gone.drawn() * 3 < below(&whole, &f[0]["box"]).drawn(),
        "{} {}",
        gone.drawn(),
        below(&whole, &f[0]["box"]).drawn()
    );
    // grey letters on the ground: no trace, no scale, not the dark of a scope
    let odd = |c: &Codes| c.px.iter().filter(|p| p.iter().max().unwrap() - p.iter().min().unwrap() > 3 || p[0] < 30).count();
    assert!(odd(&gone) == 0 && odd(&stays) > 10_000, "{} {}", odd(&gone), odd(&stays));
    stays.same(&below(&whole, &f[1]["box"]), "the other one is as it was");
    // a sheet is written, its tile says so; a frame of its own is not
    let p = k.dir.join("sheet.pdf");
    k.ok("frame_save", json!({"op": "grid", "clips": [k.clip(2), k.clip(3)], "scopes": true, "path": p}));
    assert!(pn_interchange::report::pdf::text_of(&std::fs::read(&p).unwrap()).concat().contains("no picture: missing"));
    let p = k.dir.join("frame.png");
    let e = k.no("frame_save", json!({"op": "frame", "clip": k.clip(2), "path": p}));
    assert!(e.contains("no picture") && e.contains("missing") && !p.exists(), "{e}");
    // one that nobody has seen before it went
    let n = Kit::new("missing media");
    n.lose(0);
    let o = n.ok("frame_get", json!({"op": "media", "ids": [n.media(0), n.media(1)], "scopes": true}));
    assert!(o["tiles"][0]["no_picture"][0]["fault"].is_string() && o["tiles"][1]["no_picture"].is_null(), "{o}");
    // nothing is compared with it, from either side
    for (a, b) in [(2, 3), (3, 2)] {
        let e = k.no("frame_compare", json!({"a": k.clip(a), "b": k.clip(b)}));
        assert!(e.contains("no picture") && e.contains(&k.clip(2)) && e.contains("missing"), "{e}");
    }
    let id = format!("still:{}", still["id"]);
    assert!(k.no("frame_compare", json!({"a": id, "b": k.clip(2)})).contains("no picture"));
    // the still has its picture of its own, until that is gone
    k.ok("frame_compare", json!({"a": id, "b": "0.5s"}));
    std::fs::remove_file(still["image"].as_str().unwrap()).unwrap();
    let e = k.no("frame_compare", json!({"a": id, "b": "0.5s"}));
    assert!(e.contains("no picture") && e.contains(&id) && e.contains("missing"), "{e}");
    let e = k.no("frame_compare", json!({"a": "0s", "b": k.dir.join("nowhere.png")}));
    assert!(e.contains("no picture") && e.contains("missing"), "{e}");
}
fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{v} is no number"))
}
/// What was saved is what is there: from a file, from the gallery, in the size it was saved in.
#[test]
fn a_saved_frame_is_the_frame() {
    let k = Kit::new("saved");
    for (ext, db) in [("png", 90.0), ("tif", 90.0), ("exr", 60.0)] {
        let f = k.dir.join(format!("f.{ext}"));
        k.ok("frame_save", json!({"op": "frame", "at": ["0.5s"], "path": f}));
        let o = k.ok("frame_compare", json!({"a": "0.5s", "b": f}));
        assert_eq!(o["size"], json!([640, 360]), "{o}");
        assert!(o["psnr_db"] == "identical" || num(&o["psnr_db"]) > db, "{ext} {o}");
        assert!(
            num(&o["delta_e2000_max"]) < 0.3 && num(&o["ssim_luma"]) > 0.9999 && num(&o["histogram_distance"]["luma"]) < 1e-3,
            "{ext} {o}"
        );
        // and another frame is not
        let o = k.ok("frame_compare", json!({"a": f, "b": "1.5s"}));
        assert!(num(&o["delta_e2000_mean"]) > 1.0 && num(&o["psnr_db"]) < 35.0, "{ext} {o}");
    }
    let s = k.ok("still", json!({"op": "grab", "at": "0.5s"}));
    let id = format!("still:{}", s["id"]);
    let o = k.ok("frame_compare", json!({"a": id, "b": "0.5s"}));
    assert!(o["psnr_db"] == "identical" || num(&o["psnr_db"]) > 90.0, "{o}");
    // a grade shows against the still
    k.ok("param_set", json!({"target": format!("node:{}/7", k.clips[0]), "values": {"exposure": 1.3}}));
    let o = k.ok("frame_compare", json!({"a": id, "b": "0.5s"}));
    assert!(num(&o["delta_e2000_mean"]) > 1.0 && num(&o["histogram_distance"]["luma"]) > 0.02, "{o}");
    // twice the same time is the same picture
    let o = k.ok("frame_compare", json!({"a": "0.5s", "b": "0.5s"}));
    assert_eq!((&o["psnr_db"], num(&o["delta_e2000_max"]), num(&o["ssim_luma"])), (&json!("identical"), 0.0, 1.0), "{o}");
    assert!(k.no("frame_compare", json!({"a": "still:999", "b": "0.5s"})).contains("no still:999"));
}
/// The answer holds the figures of `difference`, which are held against a reference there.
#[test]
fn the_answer_is_the_figures() {
    let k = Kit::new("figures");
    let (a, b) = (picture(300, 180, 1.0), picture(300, 180, 1.4));
    let (fa, fb) = (k.dir.join("a.png"), k.dir.join("b.png"));
    for (f, i) in [(&fa, &a), (&fb, &b)] {
        pn_media::save_image(f, i, ImageFormat::Png16, 1.0).unwrap()
    }
    let (x, y) = (pn_media::load_image(&fa).unwrap(), pn_media::load_image(&fb).unwrap());
    let r = k.run("frame_compare", json!({"a": fa, "b": fb, "image": true, "format": "png"})).unwrap();
    let o = &r.json;
    let d = difference::delta_e(&x, &y);
    let near = |v: &Value, w: f64, by: f64| assert!((num(v) - w).abs() <= by, "{v} is not {w}: {o}");
    near(&o["delta_e2000_mean"], d.mean, 5e-5);
    near(&o["delta_e2000_max"], d.max, 5e-5);
    (0..9).for_each(|i| near(&o["delta_e2000_zones"][i / 3][i % 3], d.zones[i / 3][i % 3], 5e-3));
    near(&o["psnr_db"], difference::psnr(&x, &y).unwrap(), 5e-5);
    near(&o["ssim_luma"], difference::ssim(&x, &y).unwrap(), 5e-5);
    let h = difference::histogram_distance(&x, &y);
    for (c, w) in ["luma", "r", "g", "b"].iter().zip(h) {
        near(&o["histogram_distance"][c], w, 5e-5)
    }
    assert!(h[1] == 0.0 && h[2] > 0.01, "red is the same in both, green is not: {h:?}");
    // the difference image, to the code
    let got = k.codes(&r.images[0].bytes);
    let want = difference::image(&x, &y);
    for (i, (g, w)) in got.px.iter().zip(&want.px).enumerate() {
        assert!((0..3).all(|c| (g[c] as f32 - w[c] * 255.0).abs() <= 1.0), "{i}: {g:?} {w:?}");
    }
    // only what is asked for
    let o = k.ok("frame_compare", json!({"a": fa, "b": fb, "metrics": ["ssim", "histogram"]}));
    let keys: Vec<&String> = o.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["size", "ssim_luma", "histogram_distance"]);
    assert!(k.no("frame_compare", json!({"a": fa, "b": fb, "metrics": ["vmaf"]})).contains("delta_e, psnr, ssim, histogram"));
    // pictures of other spaces: said, and colours are compared as colours
    let fc = k.dir.join("c.png");
    let mut c = x.clone();
    let (from, to) = (pn_color::space("rec709"), pn_color::space("srgb"));
    c.px.iter_mut().for_each(|p| {
        let v = from.convert(to, [p[0], p[1], p[2]].map(|v| v as f64)).map(|v| v as f32);
        p[..3].copy_from_slice(&v)
    });
    c.color_space = "srgb".into();
    pn_media::save_image(&fc, &c, ImageFormat::Png16, 1.0).unwrap();
    let o = k.ok("frame_compare", json!({"a": fa, "b": fc}));
    assert_eq!(o["spaces"], json!(["rec709", "srgb"]), "{o}");
    assert!(
        num(&o["delta_e2000_max"]) < 0.05 && num(&o["psnr_db"]) < 40.0 && o["warnings"][0].as_str().unwrap().contains("code values"),
        "{o}"
    );
    // sizes and shapes
    let fd = k.dir.join("d.png");
    pn_media::save_image(&fd, &picture(300, 181, 1.0), ImageFormat::Png16, 1.0).unwrap();
    assert!(k.no("frame_compare", json!({"a": fa, "b": fd})).contains("300x180 vs 300x181"));
    assert!(k.no("frame_compare", json!({"a": "0s", "b": fa})).contains("shape"));
    // a file of the timeline's shape decides the size
    let fe = k.dir.join("e.png");
    pn_media::save_image(&fe, &picture(320, 180, 1.0), ImageFormat::Png16, 1.0).unwrap();
    for a in [json!({"a": "0s", "b": fe}), json!({"a": fe, "b": "0s"})] {
        assert_eq!(k.ok("frame_compare", a)["size"], json!([320, 180]));
    }
    // what is no number
    let ff = k.dir.join("f.exr");
    let mut n = picture(300, 180, 1.0);
    n.px[5000][1] = f32::INFINITY;
    n.color_space = "linear-rec709".into();
    pn_media::save_image(&ff, &n, ImageFormat::Exr, 1.0).unwrap();
    assert!(k.no("frame_compare", json!({"a": fa, "b": ff})).contains("without a value"));
}
/// The histogram that is compared is the one the scopes draw.
#[test]
fn the_histogram_is_that_of_the_scopes() {
    for space in ["rec709", "pq", "display-p3"] {
        let mut i = picture(500, 300, 1.3);
        i.px.iter_mut().for_each(|p| p[0] = p[0] * 1.3 - 0.1);
        i.color_space = space.into();
        difference::shown(&mut i);
        let m = pn_render::scopes::measure_image(&pn_gpu::gpu().background, &i, 100.0).unwrap();
        let h = difference::histogram(&i);
        for c in 0..4 {
            assert_eq!(h.iter().map(|b| b[c]).sum::<u64>(), m.samples);
            // a value that lies between two codes to the last digit may go either way
            let off: i64 = h.iter().zip(&m.histogram).map(|(a, b)| (a[c] as i64 - b[c] as i64).abs()).sum();
            assert!(off <= m.samples as i64 / 5000, "{space} channel {c}: {off} of {} counted elsewhere", m.samples);
        }
    }
}
#[test]
fn what_does_not_fit_is_refused() {
    let k = Kit::new("refused");
    for (a, words) in [
        (json!({"op": "before_after", "clip": k.clip(0), "cols": 3}), "cols is even"),
        (json!({"op": "contact_sheet", "count": 25}), "from 1 to 24"),
        (json!({"op": "contact_sheet", "count": 3, "every": "1s"}), "not both"),
        (json!({"op": "contact_sheet", "every": "0.1s"}), "at most 24"),
        (json!({"op": "contact_sheet", "from": "2s", "to": "1s"}), "empty"),
        (json!({"op": "grid", "at": ["0s", "1s"], "cols": 13}), "from 1 to 12"),
        (json!({"op": "grid", "at": ["0s"], "width": 5000}), "4096"),
        (json!({"op": "media", "ids": [k.media(0)], "at": ["soon"]}), "'at'"),
    ] {
        let e = k.no("frame_get", a.clone());
        assert!(e.contains(words), "{a}: {e}");
    }
    // pages take more
    let o = k.ok("frame_save", json!({"op": "contact_sheet", "every": "0.1s", "width": 640, "path": k.dir.join("many.pdf")}));
    assert_eq!(o["frames"].as_array().unwrap().len(), 40);
    assert!(k.no("frame_save", json!({"op": "contact_sheet", "count": 241, "path": k.dir.join("more.pdf")})).contains("from 1 to 240"));
}
/// To look at: POUNCE_SHEETS=<dir>.
#[test]
fn sheets_to_look_at() {
    let Some(dir) = std::env::var_os("POUNCE_SHEETS").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let k = Kit::new("eyes");
    k.ok(
        "param_set",
        json!({"target": k.clip(0), "values": {"name": "一个很长的片段名字 with a name that goes on and on beyond its tile"}}),
    );
    for (name, tool) in [
        ("grid.png", json!({"op": "contact_sheet", "count": 8, "scopes": true})),
        ("pairs.png", json!({"op": "before_after", "clips": [k.clip(0), k.clip(1)], "scopes": true, "width": 900})),
        ("media.png", json!({"op": "media", "ids": [k.media(0), k.media(1)], "width": 900})),
        ("film.pdf", json!({"op": "contact_sheet", "every": "0.2s", "scopes": true})),
    ] {
        let mut a = tool;
        a["path"] = json!(dir.join(name));
        a["overwrite"] = json!(true);
        k.ok("frame_save", a);
    }
    // paper is white
    let mut page = pn_media::load_image(&dir.join("film.pdf")).unwrap();
    page.px.iter_mut().for_each(|p| *p = [p[0] * p[3] + 1.0 - p[3], p[1] * p[3] + 1.0 - p[3], p[2] * p[3] + 1.0 - p[3], 1.0]);
    pn_media::save_image(&dir.join("page.png"), &page, ImageFormat::Png8, 1.0).unwrap();
    k.lose(0);
    k.ok(
        "frame_save",
        json!({"op": "grid", "clips": [k.clip(1), k.clip(2)], "scopes": true, "path": dir.join("missing.png"), "overwrite": true}),
    );
}
