//! Text of titles against CoreText's own pictures, rich text, vertical text, styles; contact sheets with POUNCE_SHEETS=<dir>.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::Image;
use pn_model::schemas;
use pn_model::*;
use pn_render::text_ffi::{Face, GlyphStyle, Typeset, raster_glyph, reference_glyph, reference_line};
use pn_render::titles::{self, Encoding, Request};
use pn_render::*;

fn set(p: &mut ParamSet, json: &str) {
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    for (k, v) in v.as_object().unwrap() {
        p.set_json(schemas::title(), k, v, None).unwrap();
    }
}
fn make(json: &str) -> ParamSet {
    let mut p = ParamSet::default();
    set(&mut p, json);
    p
}
fn sdr() -> Encoding {
    Encoding::new(space("rec709"), 203.0, 100.0)
}
fn frame(p: &ParamSet, tau: f64, w: u32, h: u32) -> Image {
    let t = titles::render_title(&gpu().main, &Request { params: p, t: Time::from_secs(tau), tau, dur: 4.0, w, h, enc: sdr() }).unwrap();
    read_image(&gpu().main, &t, "rec709").unwrap()
}
fn alpha(i: &Image) -> Vec<f32> {
    i.px.iter().map(|p| p[3]).collect()
}
/// What CoreText says about a line, drawn many times larger and averaged.
fn coretext(
    text: &str,
    face: &Face,
    lang: &str,
    at: [f64; 2],
    scale: f64,
    (x0, y0, w, h): (usize, usize, usize, usize),
    outlines: bool,
    n: usize,
) -> Vec<f32> {
    let k = n as f64;
    let big = reference_line(text, face, lang, [(at[0] - x0 as f64) * k, (at[1] - y0 as f64) * k], scale * k, (w * n, h * n), outlines);
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w * n, i / w * n);
            (0..n).map(|j| big[(y + j) * w * n + x..][..n].iter().map(|v| *v as u32).sum::<u32>()).sum::<u32>() as f32 / (n * n) as f32
        })
        .collect()
}
/// Largest and mean difference in steps of 8 bits over the pixels with ink, and their number.
fn differ(a: &[f32], b: &[f32]) -> (f32, f32, usize) {
    let (mut worst, mut sum, mut n) = (0.0f32, 0.0, 0);
    for (a, b) in a.iter().zip(b) {
        let d = (a - b).abs();
        worst = worst.max(d);
        if *a > 0.0 || *b > 0.0 {
            sum += d;
            n += 1
        }
    }
    (worst, sum / n.max(1) as f32, n)
}
/// A title's coverage against the outlines and the glyphs of CoreText, and how many times larger those were drawn.
fn against_coretext(json: &str, lang: &str, w: u32, h: u32, tau: f64) -> ([(f32, f32, usize); 2], usize) {
    let p = make(json);
    let b = titles::measure_params(&p, Time::ZERO, w, h);
    assert_eq!(b.lines.len(), 1, "{json}");
    let s = schemas::title();
    let (size, weight) = (p.float(s, "size", Time::ZERO), p.float(s, "weight", Time::ZERO) as u16);
    let (face, found) = Face::resolve(p.text("font"), weight, false, size);
    assert!(found, "{json}");
    let scale = w.min(h) as f64 / 1080.0;
    let l = &b.lines[0];
    let (x0, y0) = ((b.ink.x - 4.0).max(0.0) as usize, (b.ink.y - 4.0).max(0.0) as usize);
    let (cw, ch) = ((b.ink.w + 9.0).ceil() as usize, (b.ink.h + 9.0).ceil() as usize);
    let all = alpha(&frame(&p, tau, w, h));
    let got: Vec<f32> = (0..cw * ch).map(|i| all[(y0 + i / cw) * w as usize + x0 + i % cw] * 255.0).collect();
    // as large as fits into 200 MB
    let n = [192, 128, 64].into_iter().find(|n| cw * ch * n * n < 200 << 20).unwrap_or(16);
    let of = |o| differ(&got, &coretext(p.text("text"), &face, lang, [l.carets[0].1 as f64, l.baseline as f64], scale, (x0, y0, cw, ch), o, n));
    ([of(true), of(false)], n)
}
/// title-basic: a title that stands covers every pixel as CoreText's outlines do, at one and two times, wherever it stands.
#[test]
fn raster_is_that_of_coretext() {
    let texts = [
        ("Hamburgefonstiv", "", ["", "Helvetica Neue", "New York", "Menlo"].as_slice()),
        ("永和九年歲在癸丑", "zh-Hant", ["PingFang TC", "Songti TC"].as_slice()),
        ("赛里木湖的清晨", "zh-Hans", ["", "PingFang SC", "Songti SC", "Kaiti SC"].as_slice()),
        ("ひらがなカタカナ", "ja", ["Hiragino Sans"].as_slice()),
    ];
    let (mut worst, mut mean, mut drawn, mut cases) = ((0.0f32, String::new()), 0.0f32, [0.0f32; 2], 0);
    let (mut fine, mut finest, mut fines) = ((0.0f32, String::new()), (0.0f32, String::new()), 0);
    for (text, lang, fonts) in texts {
        for font in fonts {
            for (size, weight) in [(18.0, 400), (47.5, 600), (96.0, 300), (150.0, 600)] {
                for (w, h) in [(1920u32, 1080u32), (3840, 2160)] {
                    let json = format!(
                        r##"{{"text":"{text}","font":"{font}","size":{size},"weight":{weight},"align":0,"position":[0.0513, 0.4871],"max_width":3}}"##
                    );
                    let ([(d, m, n), (gd, gm, _)], large) = against_coretext(&json, lang, w, h, 2.0);
                    assert!(n > 300, "{json}: there is ink");
                    if large >= 64 {
                        fines += 1;
                        let f = if large == 64 { &mut fine } else { &mut finest };
                        if d > f.0 {
                            *f = (d, format!("{json} {w}x{h} {large} times"))
                        }
                        continue;
                    }
                    if d > worst.0 {
                        worst = (d, format!("{json} {w}x{h}"))
                    }
                    (mean, cases) = (mean + m, cases + 1);
                    drawn = [drawn[0].max(gd), drawn[1] + gm];
                }
            }
        }
    }
    let n = cases as f32;
    eprintln!(
        "from CoreText's outlines: largest {:.2} of 255 ({}), mean {:.3}; from its drawn glyphs: largest {:.1}, mean {:.3}",
        worst.0,
        worst.1,
        mean / n,
        drawn[0],
        drawn[1] / n
    );
    eprintln!("whole lines ({fines}) against outlines drawn 64 times larger: largest {:.2} of 255 ({}); 128 times and more: {:.2} ({})", fine.0, fine.1, finest.0, finest.1);
    // The lines a curve is cut into are a quarter of a pixel off in the large picture too. Drawn 64 times larger that is one step of 8 bits for an
    // edge; lines too large for that are drawn 16 times larger, four steps for an edge and twice that where two meet in a pixel.
    assert!(fine.0 <= 2.0 && fines > 20, "{} {}", fine.0, fine.1);
    // drawn larger still there is less of that: what is left is ours
    assert!(finest.0 <= 1.5, "{} {}", finest.0, finest.1);
    assert!(worst.0 <= 10.0 && mean / n <= 0.2, "{} {} {}", worst.0, worst.1, mean / n);
}

/// Single glyphs against CoreText's outlines drawn many times larger: CoreGraphics cuts curves into lines a quarter of a pixel off, whatever it is
/// asked, so the picture is as large as it can be (a quarter of a pixel of 128 is half a step of 8 bits).
#[test]
fn glyphs_cover_what_their_outlines_do() {
    let mut worst = [(0.0f32, String::new()), (0.0f32, String::new())];
    let mut n = [0; 2];
    for (font, weights, text) in [
        ("Helvetica Neue", &[400u16, 700][..], "gS&"),
        ("Songti SC", &[400, 900], "赛湖"),
        ("PingFang SC", &[200, 400, 600], "晨永鬱"),
        ("New York", &[400, 900], "g8Q"),
        ("SF Pro", &[100, 900], "&@g"),
        ("", &[100, 300, 600, 900], "8赛Bg国"),
    ] {
        for weight in weights {
            for size in [17.0f32, 46.0, 90.0] {
                let face = Face::resolve(font, *weight, false, size).0;
                let t = Typeset::new(text, &face, &[], "zh-Hans", true);
                for r in t.line(0..t.len16).runs {
                    for g in r.glyphs {
                        let st = GlyphStyle { phase: [0.37, 0.81], ..GlyphStyle::plain(1.0) };
                        let k = ((6000.0 / size) as usize).min(160);
                        let (a, b) = (raster_glyph(&r.face, g.gid, &st).unwrap(), reference_glyph(&r.face, g.gid, &st, k).unwrap());
                        assert_eq!((a.w, a.h, a.left, a.top), (b.w, b.h, b.left, b.top));
                        let f = |v: &[u8]| v.iter().map(|x| *x as f32).collect::<Vec<_>>();
                        let (d, m, _) = differ(&f(&a.fill), &f(&b.fill));
                        let v = r.face.name().starts_with('.') as usize;
                        n[v] += 1;
                        let w = &mut worst[v];
                        if d > w.0 {
                            *w = (d, format!("{font} {weight} {size} glyph {} of {}, mean {m:.3}", g.gid, r.face.name()))
                        }
                    }
                }
            }
        }
    }
    eprintln!("largest difference of a glyph from its outline: {} of 255 ({} glyphs), variable fonts {} ({})", worst[0].0, n[0], worst[1].0, n[1]);
    assert!(worst[0].0 <= 1.0 && worst[1].0 <= 1.0 && n[1] > 60, "{worst:?}");
}

/// What a frame of a title costs the thread that draws it, once its letters are made (the plan before it makes them on another thread): at most
/// 0.4 ms, whatever moves.
#[test]
fn frames_are_cheap() {
    let long = "光是时间的笔触，它在赛里木湖的清晨里慢慢展开 Light writes time";
    let cases = [
        ("still", format!(r##"{{"text":"{long}","size":60}}"##), 0.1),
        ("letters rise", format!(r##"{{"text":"{long}","size":60,"anim_in":13,"anim_in_dur":3}}"##), 0.4),
        ("letters blur", format!(r##"{{"text":"{long}","size":60,"anim_in":7,"anim_in_dur":3}}"##), 0.4),
        (
            "wave, three strokes, glow",
            format!(
                r##"{{"text":"{long}","size":60,"anim_hold":8,"stroke_width":3,"stroke2_width":3,"stroke3_width":2,"glow":1,"shadow":1,"bevel":1,"fill":1}}"##
            ),
            0.4,
        ),
        ("columns", format!(r##"{{"text":"{long}","size":60,"direction":1,"anim_in":12,"anim_in_dur":3}}"##), 0.4),
    ];
    let q = &gpu().main;
    for (name, json, most) in cases {
        let p = make(&json);
        let one = |k: i64| {
            let t = Time::from_scale(300 + k, 100);
            let r = Request { params: &p, t, tau: 0.3 + k as f64 * 0.01, dur: 8.0, w: 3840, h: 2160, enc: sdr() };
            let at = pn_base::sys::thread_time();
            let x = titles::render_title(q, &r).unwrap();
            let d = (pn_base::sys::thread_time() - at).as_secs_f64() * 1000.0;
            drop(x);
            d
        };
        let first = one(0);
        for k in 0..20 {
            one(k);
        }
        let mut v: Vec<f64> = (20..140).map(one).collect();
        v.sort_by(f64::total_cmp);
        let (median, high) = (v[v.len() / 2], v[v.len() * 9 / 10]);
        eprintln!("largest cost: {name}: {median:.3} ms in the middle, {high:.3} ms in nine of ten, first {first:.1} ms");
        // the limit is one of what is delivered; code that is not optimised and looks for mistakes costs more
        let most = if cfg!(debug_assertions) { 2.5 * most } else { most };
        assert!(median <= most, "{name}: {median:.3} ms in the middle");
    }
}

/// Which layer of a title costs how much: POUNCE_COST=1 prints it.
#[test]
fn what_costs() {
    if std::env::var_os("POUNCE_COST").is_none() {
        return;
    }
    let long = "光是时间的笔触，它在赛里木湖的清晨里慢慢展开 Light writes time";
    let base = format!(r##""text":"{long}","size":60,"anim_hold":8"##);
    for (name, more) in [
        ("wave", ""),
        ("wave, a shadow", r##","shadow":1"##),
        ("wave, a glow", r##","glow":1"##),
        ("wave, a bevel", r##","bevel":1"##),
        ("wave, a stroke", r##","stroke_width":3"##),
        ("wave, three strokes", r##","stroke_width":3,"stroke2_width":3,"stroke3_width":2"##),
        ("wave, a gradient", r##","fill":1"##),
        ("wave, all", r##","stroke_width":3,"stroke2_width":3,"stroke3_width":2,"glow":1,"shadow":1,"bevel":1,"fill":1"##),
    ] {
        let p = make(&format!("{{{base}{more}}}"));
        let q = &gpu().main;
        let one = |k: i64| {
            let r = Request { params: &p, t: Time::from_scale(300 + k, 100), tau: 0.3 + k as f64 * 0.01, dur: 8.0, w: 3840, h: 2160, enc: sdr() };
            let at = pn_base::sys::thread_time();
            let x = titles::render_title(q, &r).unwrap();
            let d = (pn_base::sys::thread_time() - at).as_secs_f64() * 1000.0;
            drop(x);
            d
        };
        (0..40).for_each(|k| drop(one(k)));
        let mut v: Vec<f64> = (40..640).map(one).collect();
        v.sort_by(f64::total_cmp);
        println!("{name:22} {:.3} ms in the middle, {:.3} in nine of ten", v[v.len() / 2], v[v.len() * 9 / 10]);
    }
}

/// title-scroll: every frame moves by the same way; in whole pixels when that is asked for; the first and the last lines stand as long as they should.
#[test]
fn rolls_are_even() {
    let (w, h) = (640u32, 360u32);
    let frame_s = 0.04;
    let at = |p: &ParamSet, k: i32, dur: f64| {
        // what the timeline asks for: the moment a frame begins
        let tau = k as f64 * frame_s;
        let t = titles::render_framed(
            &gpu().main,
            &Request { params: p, t: Time::from_secs(tau), tau, dur, w, h, enc: sdr() },
            &[],
            Time::from_secs(tau),
            frame_s,
        )
        .unwrap();
        read_image(&gpu().main, &t, "rec709").unwrap()
    };
    // mean of the ink along the way, from the rows or columns that are whole in both pictures
    let place = |i: &Image, down: bool| {
        let (mut sum, mut n) = (0.0f64, 0.0f64);
        for y in 0..h {
            for x in 0..w {
                let a = i.px[(y * w + x) as usize][3] as f64;
                sum += a * if down { y } else { x } as f64;
                n += a
            }
        }
        (n > 0.0).then_some(sum / n)
    };
    for (json, down) in [(r##"{"text":"滚动","size":60,"roll":1}"##, true), (r##"{"text":"横移","size":60,"roll":2}"##, false)] {
        let dur = 4.0;
        for snap in [false, true] {
            let mut p = make(json);
            p.set(schemas::title(), "roll_snap", [snap as u8 as f32, 0.0, 0.0, 0.0], None).unwrap();
            let r = titles::roll_speed(&p, Time::from_secs(dur), Time::from_secs(frame_s), w, h).unwrap();
            assert!(!snap || (r.pixels_per_frame - r.pixels_per_frame.round()).abs() < 1e-4, "{r:?}");
            // the middle of the way: the text is whole in the frame
            let v: Vec<f64> = (42..54).filter_map(|k| place(&at(&p, k, dur), down)).collect();
            let steps: Vec<f64> = v.windows(2).map(|s| s[0] - s[1]).collect();
            assert!(steps.len() > 8);
            for s in &steps {
                assert!((s - r.pixels_per_frame as f64).abs() < if snap { 0.005 } else { 0.03 }, "{json} snap {snap}: {s} of {r:?}");
            }
            // it begins and ends out of the frame
            assert!(place(&at(&p, 0, dur), down).is_none() && place(&at(&p, 100, dur), down).is_none(), "{json} {snap}");
        }
    }
    // the first line stands for a second, the last for two
    let text = (1..40).map(|i| format!("第{i}行")).collect::<Vec<_>>().join("\\n");
    let p = make(&format!(r##"{{"text":"{text}","size":60,"roll":1,"roll_hold":[1,2]}}"##));
    let pic = |k: i32| at(&p, k, 10.0).px;
    assert!(pic(0) == pic(20) && pic(20) != pic(30), "it stands, then it moves");
    assert!(pic(205) == pic(245) && pic(190) != pic(205), "it moves, then it stands");
}
