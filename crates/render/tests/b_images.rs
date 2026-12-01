//! title-rich-text, "inline images": a picture between the letters of a title, measured in the picture that is drawn.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::Image;
use pn_model::*;
use pn_render::titles::{self, Encoding, Request};
use pn_render::*;
use serde_json::{Value, json};
use std::path::PathBuf;

const W: u32 = 1920;
const H: u32 = 1080;
/// Pixels of an em: a title's size is in points of 1080 lines.
const EM: f32 = 120.0;
const LEFT: [f32; 3] = [200.0 / 255.0, 100.0 / 255.0, 50.0 / 255.0];
const RIGHT: [f32; 3] = [40.0 / 255.0, 90.0 / 255.0, 220.0 / 255.0];

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/b_images/{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    /// Two fields side by side, `a` and `b`, `w` by `h`.
    fn png(&self, name: &str, w: u32, h: u32, a: [f32; 3], b: [f32; 3]) -> String {
        let px = (0..w * h).map(|i| if i % w < w / 2 { [a[0], a[1], a[2], 1.0] } else { [b[0], b[1], b[2], 1.0] });
        let i = Image { w, h, px: px.collect(), color_space: "srgb".into() };
        let p = self.0.join(name);
        std::fs::write(&p, pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
        std::fs::canonicalize(p).unwrap().to_string_lossy().into_owned()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn params(v: Value, runs: Vec<TextRun>) -> ParamSet {
    let mut p = ParamSet::default();
    let base = json!({"font": "Helvetica Neue", "size": 120, "color": [1, 1, 1, 1], "align": "center", "max_width": 4});
    for (k, x) in base.as_object().unwrap().iter().chain(v.as_object().unwrap()) {
        p.set_json(schemas::title(), k, x, None).unwrap_or_else(|e| panic!("{k}: {e:#}"));
    }
    titles::rich_params(&p, &runs)
}
fn image(from: u32, to: u32, path: &str) -> TextRun {
    TextRun { image: path.into(), ..TextRun::over(from, to) }
}
fn draw(p: &ParamSet, out: &str) -> Image {
    let enc = Encoding::new(space(out), 203.0, if out == "rec709" { 100.0 } else { 1000.0 });
    let t = titles::render_title(&gpu().main, &Request { params: p, t: Time::from_secs(2.0), tau: 2.0, dur: 4.0, w: W, h: H, enc }).unwrap();
    read_image(&gpu().main, &t, out).unwrap()
}
/// Where a colour stands: x0, y0, x1, y1 of the pixels of it.
fn field(i: &Image, c: [f32; 3]) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (k, p) in i.px.iter().enumerate() {
        if p[3] > 0.99 && (0..3).all(|j| (p[j] - c[j]).abs() < 0.02) {
            let (x, y) = ((k as u32 % W) as f32, (k as u32 / W) as f32);
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1.0), b[3].max(y + 1.0)]
        }
    }
    b
}
fn swatch(out: &str, c: [f32; 3]) -> [f32; 3] {
    let s = Encoding::new(space(out), 203.0, if out == "rec709" { 100.0 } else { 1000.0 }).swatch([c[0], c[1], c[2], 1.0]);
    [s[0], s[1], s[2]]
}
fn caret(p: &ParamSet, byte: usize) -> f32 {
    let b = titles::measure_params(p, Time::ZERO, W, H);
    b.lines[0].caret(byte, b.vertical).0.x
}

/// As high as a line is, as wide as it is then, in its colours, in SDR, PQ and HLG; what comes behind it is moved by its width, whatever stood for it.
#[test]
fn a_picture_stands_between_letters() {
    let d = Dir::new("stands");
    let f = d.png("a.png", 400, 200, LEFT, RIGHT);
    for text in ["AB\u{FFFC}CD", "AB■CD", "ABwwwCD"] {
        let (from, to) = (2, text.chars().count() as u32 - 2);
        let p = params(json!({"text": text}), vec![image(from, to, &f)]);
        for out in ["rec709", "pq", "hlg"] {
            let i = draw(&p, out);
            let (a, b) = (field(&i, swatch(out, LEFT)), field(&i, swatch(out, RIGHT)));
            assert!((a[2] - a[0] - EM).abs() <= 1.5 && (a[3] - a[1] - EM).abs() <= 1.5 && (b[2] - b[0] - EM).abs() <= 1.5, "{text} {out}: {a:?} {b:?}");
            assert!((a[2] - b[0]).abs() <= 2.0 && (a[1] - b[1]).abs() < 1.0, "{text} {out}: {a:?} {b:?}");
        }
        // the caret goes over it by its width, the text is as long as its letters and the picture
        let bytes: Vec<usize> = text.char_indices().map(|c| c.0).collect();
        let w = caret(&p, bytes[to as usize]) - caret(&p, bytes[from as usize]);
        assert!((w - 2.0 * EM).abs() < 0.1, "{text}: {w}");
        let plain = |t: &str| {
            let b = titles::measure_params(&params(json!({"text": t}), vec![]), Time::ZERO, W, H);
            b.text.w
        };
        let all = titles::measure_params(&p, Time::ZERO, W, H).text.w;
        assert!((all - plain("AB") - plain("CD") - 2.0 * EM).abs() < 0.04 * EM, "{text}: {all}");
        // it stands on the line as capitals do: its middle is theirs
        let b = titles::measure_params(&p, Time::ZERO, W, H);
        let a = field(&draw(&p, "rec709"), swatch("rec709", LEFT));
        let mid = (a[1] + a[3]) * 0.5 - b.lines[0].baseline;
        assert!((mid + 0.38 * EM).abs() < 1.5, "{text}: {mid}");
    }
    // the size of its run, and the colour of the next one
    let mut half = image(2, 3, &f);
    half.size = Some(0.5);
    let red = TextRun { color: Some([1.0, 0.0, 0.0, 1.0]), ..TextRun::over(3, 4) };
    let p = params(json!({"text": "AB\u{FFFC}CD"}), vec![half, red]);
    let i = draw(&p, "rec709");
    let (a, r) = (field(&i, swatch("rec709", LEFT)), field(&i, [1.0, 0.0, 0.0]));
    assert!((a[2] - a[0] - 0.5 * EM).abs() <= 1.5 && (a[3] - a[1] - 0.5 * EM).abs() <= 1.5, "{a:?}");
    assert!(r[0] > a[2] && r[2] - r[0] > 0.4 * EM && r[2] - r[0] < EM, "the letter behind it has its own colour: {r:?} {a:?}");
}
/// Lines may end on either side of it and are never longer than they may be; in columns it stands upright, no wider than they are.
#[test]
fn it_is_laid_out_like_a_letter() {
    let d = Dir::new("laid");
    let f = d.png("a.png", 480, 240, LEFT, RIGHT);
    let text = "这里有一个图标\u{FFFC}放在中间的位置";
    for w in (20..90).step_by(5) {
        let p = params(json!({"text": text, "font": "PingFang SC", "max_width": w as f64 / 100.0}), vec![image(7, 8, &f)]);
        let b = titles::measure_params(&p, Time::ZERO, W, H);
        let room = w as f32 / 100.0 * W as f32;
        assert!(b.lines.iter().all(|l| l.rect.w <= room + 1.0), "{w}: {:?}", b.lines.iter().map(|l| l.rect.w).collect::<Vec<_>>());
        assert_eq!(b.lines.iter().map(|l| &text[l.start..l.end]).collect::<String>(), text);
        let a = field(&draw(&p, "rec709"), swatch("rec709", LEFT));
        assert!((a[2] - a[0] - EM).abs() <= 1.5, "{w}: {a:?}");
    }
    let p = params(json!({"text": "图\u{FFFC}标", "font": "PingFang SC", "direction": "vertical"}), vec![image(1, 2, &f)]);
    let b = titles::measure_params(&p, Time::ZERO, W, H);
    let i = draw(&p, "rec709");
    let (a, c) = (field(&i, swatch("rec709", LEFT)), field(&i, swatch("rec709", RIGHT)));
    // half an em of each colour side by side: it is not turned
    assert!((a[2] - a[0] - 0.5 * EM).abs() <= 1.5 && (a[3] - a[1] - 0.5 * EM).abs() <= 1.5 && (c[0] - a[2]).abs() <= 2.0, "{a:?} {c:?}");
    let column = b.lines[0].rect;
    assert!(((a[0] + c[2]) * 0.5 - (column.x + 0.5 * column.w)).abs() < 2.0, "{a:?} {c:?} {column:?}");
    // between the two characters
    let y: Vec<f32> = b.lines[0].carets.iter().map(|c| c.1).collect();
    assert!(a[1] > y[1] - 1.0 && a[3] < y[2] + 1.0 && (y[2] - y[1] - 0.5 * EM).abs() < 0.3 * EM, "{a:?} {y:?}");
}
/// Strokes and shadows go around it as around letters, and the box that is told holds all of it.
#[test]
fn it_has_strokes_and_shadows() {
    let d = Dir::new("strokes");
    let f = d.png("a.png", 400, 200, LEFT, RIGHT);
    let p = params(json!({"text": "\u{FFFC}", "stroke_width": 10, "stroke_color": [0, 1, 0, 1]}), vec![image(0, 1, &f)]);
    let i = draw(&p, "rec709");
    let (a, g) = (field(&i, swatch("rec709", LEFT)), field(&i, swatch("rec709", [0.0, 1.0, 0.0])));
    assert!((a[0] - g[0] - 10.0).abs() <= 1.5 && (a[1] - g[1] - 10.0).abs() <= 1.5, "{a:?} {g:?}");
    let p = params(json!({"text": "a\u{FFFC}", "shadow": true, "shadow_blur": 20, "shadow_offset": [30, 40], "glow": true, "glow_radius": 30}), vec![image(1, 2, &f)]);
    let (i, o) = (draw(&p, "rec709"), titles::measure_params(&p, Time::ZERO, W, H).outer);
    for (k, px) in i.px.iter().enumerate().filter(|p| p.1[3] > 0.01) {
        let (x, y) = ((k as u32 % W) as f32, (k as u32 / W) as f32);
        assert!(x > o.x - 1.5 && y > o.y - 1.5 && x < o.r() + 0.5 && y < o.b() + 0.5, "{x} {y} {px:?} {o:?}");
    }
}
/// A file that is not there is a frame of one em, said once; one that is replaced is shown as it is now.
#[test]
fn files_come_and_go() {
    let d = Dir::new("files");
    assert!(titles::picture_aspect("/nowhere/at/all.png").is_none());
    let p = params(json!({"text": "A\u{FFFC}B"}), vec![image(1, 2, "/nowhere/at/all.png")]);
    let w = caret(&p, 4) - caret(&p, 1);
    assert!((w - EM).abs() < 0.1, "{w}");
    let grey = draw(&p, "rec709").px.iter().filter(|p| p[3] > 0.5 && p[0] > 0.3 && p[0] < 0.75 && (p[0] - p[2]).abs() < 0.02).count();
    assert!(grey > 500, "a frame stands for it: {grey}");
    let f = d.png("b.png", 60, 60, LEFT, LEFT);
    let p = params(json!({"text": "A\u{FFFC}B"}), vec![image(1, 2, &f)]);
    assert!((titles::picture_aspect(&f).unwrap() - 1.0).abs() < 1e-3);
    let a = field(&draw(&p, "rec709"), swatch("rec709", LEFT));
    assert!((a[2] - a[0] - EM).abs() <= 1.5, "{a:?}");
    std::thread::sleep(std::time::Duration::from_millis(20));
    d.png("b.png", 180, 60, RIGHT, RIGHT);
    let b = field(&draw(&p, "rec709"), swatch("rec709", RIGHT));
    assert!((b[2] - b[0] - 3.0 * EM).abs() <= 2.0, "{b:?}");
}
