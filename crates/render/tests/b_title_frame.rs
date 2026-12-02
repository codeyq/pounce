//! Text in a frame (title-advanced): its lines break at its width, its sides are what the text is aligned to, its middle is the position; what does not fit becomes
//! smaller, if that is wished. Without a height there is no frame and nothing is other than it was. And keyframed sizes, which break their lines as still ones do.
use pn_base::*;
use pn_media::Image;
use pn_model::*;
use pn_render::titles::{self, Encoding, Request, TitleBounds};
use pn_render::*;
use serde_json::{Value, json};

const TEXT: &str = "A frame holds these words, however many there are of them.";
fn params(v: &Value) -> ParamSet {
    let mut p = ParamSet::default();
    for (k, v) in v.as_object().unwrap() {
        if k == "runs" {
            p.set_text("runs#", &v.to_string())
        } else {
            p.set_json(schemas::title(), k, v, None).unwrap_or_else(|e| panic!("{k}: {e:#}"))
        }
    }
    p
}
fn with(more: Value) -> Value {
    let mut b = json!({"text": TEXT, "font": "Helvetica", "weight": 400, "size": 60, "max_width": 0.4, "frame_height": 0.5, "position": [0.5, 0.5]});
    more.as_object().unwrap().iter().for_each(|(k, v)| b[k] = v.clone());
    b
}
fn measure(v: &Value, t: f64, w: u32, h: u32) -> TitleBounds {
    titles::measure_params(&params(v), Time::from_secs(t), w, h)
}
fn draw(v: &Value, t: f64, w: u32, h: u32) -> Image {
    let p = params(v);
    let r = Request { params: &p, t: Time::from_secs(t), tau: t, dur: 5.0, w, h, enc: Encoding::new(pn_color::space("rec709"), 203.0, 100.0) };
    read_image(&pn_gpu::gpu().main, &titles::render_framed(&pn_gpu::gpu().main, &r, &[], Time::from_secs(t), 0.04).unwrap(), "rec709").unwrap()
}
fn ink(i: &Image) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MAX, 0.0, 0.0f32];
    for (k, p) in i.px.iter().enumerate().filter(|p| p.1[3] > 0.4) {
        let (x, y) = ((k as u32 % i.w) as f32, (k as u32 / i.w) as f32);
        b = [b[0].min(x), b[1].min(y), b[2].max(x + 1.0), b[3].max(y + 1.0)];
        let _ = p;
    }
    b
}
#[test]
fn text_is_aligned_to_the_sides_of_its_frame() {
    for (w, h) in [(960u32, 540u32), (540, 960)] {
        let (fw, fh) = (0.4 * w as f32, 0.5 * h as f32);
        for at in [[0.5f32, 0.5f32], [0.35, 0.4]] {
            let (x0, y0) = (at[0] * w as f32 - 0.5 * fw, at[1] * h as f32 - 0.5 * fh);
            for (i, align) in ["left", "center", "right", "justify"].iter().enumerate() {
                for (j, valign) in ["top", "middle", "bottom"].iter().enumerate() {
                    let v = with(json!({"align": align, "valign": valign, "position": at, "size": 30}));
                    let m = measure(&v, 0.0, w, h);
                    assert_eq!(m.frame, Some(rect(x0, y0, fw, fh)), "{w}x{h} {align} {valign}");
                    assert!(m.lines.len() > 1 && m.lines.iter().all(|l| l.rect.w <= fw + 0.5), "lines break at its width");
                    let (a, b) = ([0.0, 0.5, 1.0, 0.5][i], [0.0, 0.5, 1.0][j]);
                    let want = [x0 + (fw - m.text.w) * a, y0 + (fh - m.text.h) * b];
                    assert!((m.text.x - want[0]).abs() < 0.5 && (m.text.y - want[1]).abs() < 0.5, "{w}x{h} {align} {valign}: {:?}, not {want:?}", m.text);
                    // and so it is drawn
                    let k = ink(&draw(&v, 1.0, w, h));
                    assert!((k[0] - m.ink.x).abs() < 1.5 && (k[1] - m.ink.y).abs() < 1.5 && (k[2] - m.ink.r()).abs() < 1.5 && (k[3] - m.ink.b()).abs() < 1.5, "{align} {valign}: {k:?}, {:?}", m.ink);
                    assert!(k[0] > x0 - 1.0 && k[2] < x0 + fw + 1.0 && k[1] > y0 - 1.0 && k[3] < y0 + fh + 1.0, "it is in its frame");
                }
            }
        }
    }
    // a frame as large as twice the frame is the same picture, twice as large
    let (a, b) = (measure(&with(json!({})), 0.0, 480, 270), measure(&with(json!({})), 0.0, 960, 540));
    assert!(a.lines.len() == b.lines.len() && (a.text.x * 2.0 - b.text.x).abs() < 0.6 && (a.text.h * 2.0 - b.text.h).abs() < 0.6);
    // columns: the width is where they are put beside each other, the height is where they break
    let v = json!({"text": "一二三四五六七八九十一二三四五六七八九十", "font": "PingFang SC", "size": 60, "direction": "vertical", "max_width": 0.5, "frame_height": 0.4, "align": "left", "valign": "top", "position": [0.5, 0.5]});
    let m = measure(&v, 0.0, 960, 540);
    let f = m.frame.unwrap();
    assert!((f.w - 0.4 * 960.0).abs() < 0.1 && (f.h - 0.5 * 540.0).abs() < 0.1 && m.lines.len() > 1 && (m.text.x - f.x).abs() < 0.6 && (m.text.y - f.y).abs() < 0.6, "{f:?} {:?}", m.text);
}
/// Without a height the text is where it always was, whatever the rest says; a frame about a text in the middle changes nothing either; a roll and a path have none.
#[test]
fn without_a_height_there_is_no_frame() {
    let (w, h) = (640, 360);
    let plain = draw(&with(json!({"frame_height": 0})), 1.0, w, h).px;
    assert!(draw(&with(json!({"frame_height": 0, "frame_fit": "shrink", "size": 60})), 1.0, w, h).px == plain);
    assert!(draw(&with(json!({})), 1.0, w, h).px == plain, "in the middle of a frame that holds it");
    assert!(draw(&with(json!({"frame_fit": "shrink"})), 1.0, w, h).px == plain, "nothing is smaller that fits");
    assert!(draw(&with(json!({"align": "left", "valign": "top"})), 1.0, w, h).px != draw(&with(json!({"align": "left", "valign": "top", "frame_height": 0})), 1.0, w, h).px);
    for more in [json!({"path": "circle", "path_radius": 0.35, "max_width": 4}), json!({"roll": "roll_up"})] {
        let of = |fh: f64| {
            let mut v = with(more.clone());
            (v["frame_height"], v["frame_fit"]) = (json!(fh), json!("shrink"));
            draw(&v, 2.0, w, h).px
        };
        assert!(of(0.0) == of(0.2), "{more}");
    }
}
/// What does not fit is as large as it can be and fits; lines break as they do at that size; strokes are as wide as they were.
#[test]
fn too_much_text_becomes_smaller() {
    let (w, h) = (960u32, 540u32);
    for (text, fw, fh) in [(TEXT, 0.4, 0.2), (TEXT, 0.2, 0.5), ("Unbreakable", 0.15, 0.5), ("光是时间的笔触，字排成行，行排成段。", 0.3, 0.15), ("One\nTwo\nThree\nFour\nFive", 0.8, 0.3)] {
        let v = with(json!({"text": text, "font": "PingFang SC", "size": 160, "max_width": fw, "frame_height": fh, "frame_fit": "shrink", "align": "left", "valign": "top"}));
        let m = measure(&v, 0.0, w, h);
        let f = m.frame.unwrap();
        assert!(m.text.w <= f.w + 0.6 && m.text.h <= f.h + 0.6, "{text}: {:?} in {f:?}", m.text);
        // the size that it has got, from a line of it: at a size 4 % larger a still title does not fit any more
        let size = m.lines[0].rect.h / 1.2 / (h as f32 / 1080.0);
        let at = |k: f32| measure(&with(json!({"text": text, "font": "PingFang SC", "size": size * k, "max_width": fw, "frame_height": 0})), 0.0, w, h).text;
        let (same, larger) = (at(1.0), at(1.04));
        assert!((same.w - m.text.w).abs() < 1.5 && (same.h - m.text.h).abs() < 1.5, "{text}: as a still title of {size:.1} pt: {same:?}, {:?}", m.text);
        assert!(larger.w > f.w || larger.h > f.h, "{text}: at {:.1} pt it would fit as well: {larger:?} in {f:?}", size * 1.04);
        let k = ink(&draw(&v, 1.0, w, h));
        assert!(k[0] > f.x - 2.0 && k[2] < f.r() + 2.0 && k[1] > f.y - 2.0 && k[3] < f.b() + 2.0, "{text}: {k:?} in {f:?}");
        // what may run over does
        let over = measure(&with(json!({"text": text, "font": "PingFang SC", "size": 160, "max_width": fw, "frame_height": fh})), 0.0, w, h);
        assert!(over.text.w > f.w + 2.0 || over.text.h > f.h + 2.0, "{text}");
    }
    // parts of other sizes are smaller in proportion
    let runs = json!([{"from": 0, "to": 3, "size": 2.0}]);
    let v = with(json!({"text": "Big small words", "size": 120, "max_width": 0.2, "frame_height": 0.2, "frame_fit": "shrink", "runs": runs}));
    let m = measure(&v, 0.0, w, h);
    assert!(m.text.h <= m.frame.unwrap().h + 0.6 && m.text.w <= m.frame.unwrap().w + 0.6, "{:?}", m.text);
    // a stroke of 6 pt is 3 px wide, however small the letters have become
    let wide = |stroke: f32| {
        let k = ink(&draw(&with(json!({"text": "IIII", "size": 400, "max_width": 0.2, "frame_height": 0.2, "frame_fit": "shrink", "stroke_width": stroke})), 1.0, w, h));
        k[3] - k[1]
    };
    assert!((wide(6.0) - wide(0.0) - 6.0).abs() < 1.1, "{} {}", wide(6.0), wide(0.0));
    // with keyframes it is the size of the moment, as long as that fits
    let v = with(json!({"text": TEXT, "size": {"keys": [{"t": 0, "v": 20}, {"t": 2, "v": 160}]}, "frame_fit": "shrink", "max_width": 0.4, "frame_height": 0.4}));
    let free = with(json!({"text": TEXT, "size": {"keys": [{"t": 0, "v": 20}, {"t": 2, "v": 160}]}, "max_width": 0.4, "frame_height": 0}));
    let mut last = 0.0;
    for t in [0.0, 0.3, 0.8, 1.2, 2.0] {
        let (m, n) = (measure(&v, t, w, h), measure(&free, t, w, h));
        let f = m.frame.unwrap();
        assert!(m.text.w <= f.w + 0.6 && m.text.h <= f.h + 0.6, "at {t}: {:?}", m.text);
        let line = m.lines[0].rect.h;
        assert!(line >= last - 0.3, "at {t}: it does not become smaller while it should become larger");
        if n.text.w <= f.w && n.text.h <= f.h {
            assert!((n.text.h - m.text.h).abs() < 0.6 && n.lines.len() == m.lines.len(), "at {t}: {:?} {:?}", n.text, m.text)
        }
        last = line
    }
}
/// A title whose size has keyframes breaks its lines where a still one of that size does. (It did not break them at all.)
#[test]
fn keyframed_sizes_break_their_lines() {
    let (w, h) = (960u32, 540u32);
    for font in ["Helvetica", "PingFang SC", ""] {
        let v = |size: Value| json!({"text": TEXT, "font": font, "size": size, "max_width": 0.5});
        let keyed = v(json!({"keys": [{"t": 0, "v": 40}, {"t": 2, "v": 120}]}));
        for t in [0.0, 1.0, 2.0] {
            let size = params(&keyed).float(schemas::title(), "size", Time::from_secs(t));
            let (a, b) = (measure(&keyed, t, w, h), measure(&v(json!(size)), t, w, h));
            assert!(b.lines.len() > 1, "{size}");
            let ends = |m: &TitleBounds| m.lines.iter().map(|l| (l.start, l.end)).collect::<Vec<_>>();
            assert_eq!(ends(&a), ends(&b), "{font} at {t}: {size} pt");
            assert!((a.text.w - b.text.w).abs() < 0.02 * b.text.w && (a.text.h - b.text.h).abs() < 0.02 * b.text.h, "{font} at {t}: {:?} {:?}", a.text, b.text);
            let k = ink(&draw(&keyed, t, w, h));
            assert!(k[2] - k[0] < 0.5 * w as f32 + 4.0, "{font} at {t}: {k:?}");
        }
    }
}
