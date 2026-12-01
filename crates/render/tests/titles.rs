//! Titles: structure, bounds, animation continuity, CJK wrapping, resolution independence, color; contact sheets with POUNCE_SHEETS=<dir>.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::Image;
use pn_model::schemas::{self, TITLE_PRESETS};
use pn_model::*;
use pn_render::text_ffi::{Canvas, Face};
use pn_render::titles::{self, Encoding, Request};
use pn_render::*;

const SDR: &str = "rec709";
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
fn frame(p: &ParamSet, tau: f64, dur: f64, w: u32, h: u32, enc: Encoding) -> Image {
    let t = titles::render_title(&gpu().main, &Request { params: p, t: Time::from_secs(tau), tau, dur, w, h, enc }).unwrap();
    read_image(&gpu().main, &t, SDR).unwrap()
}
fn sdr() -> Encoding {
    Encoding::new(space(SDR), 203.0, 100.0)
}
fn shot(p: &ParamSet, tau: f64, w: u32, h: u32) -> Image {
    frame(p, tau, 4.0, w, h, sdr())
}
/// Pixel bounds of alpha above a threshold: x0, y0, x1, y1 (exclusive).
fn ink(i: &Image, thr: f32) -> [f32; 4] {
    let mut b = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    for y in 0..i.h {
        for x in 0..i.w {
            if i.px[(y * i.w + x) as usize][3] > thr {
                b = [b[0].min(x as f32), b[1].min(y as f32), b[2].max(x as f32 + 1.0), b[3].max(y as f32 + 1.0)];
            }
        }
    }
    b
}
fn near(a: f32, b: f32, tol: f32, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} vs {b}")
}

// ------------------------------------------------------------------ structure
#[test]
fn measured_bounds_match_pixels() {
    let (w, h) = (1280, 720);
    for json in [
        r##"{"text":"Hxg 标题","size":90}"##,
        r##"{"text":"Left\nmulti 行","size":60,"align":0,"valign":0,"position":[0.1,0.1],"stroke_width":6}"##,
        r##"{"text":"Right","size":80,"align":2,"valign":2,"position":[0.95,0.9],"italic":1,"weight":800}"##,
        r##"{"text":"姓名\n职务 Title","size":60,"align":0,"line":1,"position":[0.2,0.5]}"##,
        r##"{"text":"مرحبا 2026","size":70}"##,
    ] {
        let p = make(json);
        let m = titles::measure_params(&p, Time::ZERO, w, h);
        let i = ink(&shot(&p, 2.0, w, h), 0.02);
        let stroke = p.float(schemas::title(), "stroke_width", Time::ZERO) * 720.0 / 1080.0;
        let accent = m.accent;
        let want = [m.ink.x - stroke, m.ink.y - stroke, m.ink.r() + stroke, m.ink.b() + stroke];
        let want = match accent {
            Some(a) => [want[0].min(a.x), want[1].min(a.y), want[2].max(a.r()), want[3].max(a.b())],
            None => want,
        };
        // synthetic slant of CJK fallback glyphs is not part of the outline metrics
        let tol = if json.contains("italic") { 3.0 } else { 1.6 };
        for (k, n) in ["left", "top", "right", "bottom"].iter().enumerate() {
            near(i[k], want[k], tol, &format!("{json} {n}"));
        }
        assert!(
            m.outer.x <= i[0] + 1.0 && m.outer.y <= i[1] + 1.0 && m.outer.r() >= i[2] - 1.0 && m.outer.b() >= i[3] - 1.0,
            "{json} outer {:?} {i:?}",
            m.outer
        );
        assert!(!m.missing_font);
    }
    assert!(titles::measure_params(&make(r##"{"text":"x","font":"No Such Font 7"}"##), Time::ZERO, w, h).missing_font);
}
#[test]
fn anchors_follow_alignment() {
    let (w, h) = (1920, 1080);
    for (a, fx) in [(0, 0.0), (1, 0.5), (2, 1.0)] {
        for (v, fy) in [(0, 0.0), (1, 0.5), (2, 1.0)] {
            let p = make(&format!(r##"{{"text":"Anchor\nline two","size":80,"align":{a},"valign":{v},"position":[0.4,0.6]}}"##));
            let m = titles::measure_params(&p, Time::ZERO, w, h);
            near(m.text.x + m.text.w * fx, 0.4 * 1920.0, 0.01, "x");
            near(m.text.y + m.text.h * fy, 0.6 * 1080.0, 0.01, "y");
            assert_eq!(m.lines.len(), 2);
            // carets cover the source text in order
            let c: Vec<usize> = m.lines.iter().flat_map(|l| l.carets.iter().map(|c| c.0)).collect();
            assert_eq!(c, (0..=6).chain(7..=15).collect::<Vec<_>>());
            assert!(m.lines[0].carets.windows(2).all(|w| w[1].1 > w[0].1));
        }
    }
    // toggling box or accent line never moves the text
    let base = titles::measure_params(&make(r##"{"text":"姓名\n职务","size":44,"align":0,"position":[0.1,0.8]}"##), Time::ZERO, w, h);
    let boxed =
        titles::measure_params(&make(r##"{"text":"姓名\n职务","size":44,"align":0,"position":[0.1,0.8],"box":1}"##), Time::ZERO, w, h);
    assert_eq!(base.text, boxed.text);
    let b = boxed.background.unwrap();
    near(b.x, boxed.text.x - 28.0, 0.01, "box pad x");
    near(b.y, boxed.text.y - 14.0, 0.01, "box pad y");
}
/// title-basic: each thing a title is set to, seen in its picture: were one of them ignored, its part of this fails.
#[test]
fn each_setting_is_in_the_picture() {
    let (w, h) = (1920, 1080);
    let shown = |text: &str, rest: &str| shot(&make(&format!(r##"{{"text":"{text}","max_width":4{rest}}}"##)), 2.0, w, h);
    let mass = |i: &Image| i.px.iter().map(|p| p[3] as f64).sum::<f64>();
    let apart = |a: &Image, b: &Image| a.px.iter().zip(&b.px).filter(|(a, b)| (a[3] - b[3]).abs() > 0.5).count();
    // font and weight: CoreText's own names of the faces, and a picture of each. (That these are drawn as CoreText draws them: titles_text.)
    let mut pictures: Vec<(String, Image)> = vec![];
    for (font, weight, face) in [
        ("Helvetica Neue", 300, "HelveticaNeue-Light"),
        ("Helvetica Neue", 400, "HelveticaNeue"),
        ("Helvetica Neue", 700, "HelveticaNeue-Bold"),
        ("Menlo", 400, "Menlo-Regular"),
        ("Menlo", 700, "Menlo-Bold"),
        ("PingFang SC", 600, "PingFangSC-Semibold"),
        ("Songti SC", 900, "STSongti-SC-Black"),
    ] {
        assert_eq!(Face::resolve(font, weight, false, 120.0).0.name(), face);
        let i = shown("Hg 清晨", &format!(r##","size":120,"font":"{font}","weight":{weight}"##));
        for (other, o) in &pictures {
            assert!(apart(&i, o) > 1000, "{face} and {other}: {} pixels", apart(&i, o));
        }
        pictures.push((face.into(), i));
    }
    let stems: Vec<f64> = (1..=9).map(|n| mass(&shown("llll", &format!(r##","size":200,"weight":{}"##, n * 100)))).collect();
    assert!(stems.windows(2).all(|w| w[1] > w[0] * 1.03), "each weight is heavier than the one before: {stems:?}");
    // size: an H is as high as the capitals of the face at that size
    let capitals = 0.714;
    for size in [60.0f32, 120.0, 300.0, 700.0] {
        let b = ink(&shown("H", &format!(r##","size":{size},"font":"Helvetica Neue","weight":400"##)), 0.5);
        near(b[3] - b[1], size * capitals, 1.0, &format!("{size}"));
    }
    // colour: of the letters, in their middle
    for (hex, rgb) in [("#ff9e33", [255.0, 158.0, 51.0]), ("#204080", [32.0, 64.0, 128.0]), ("#ffffff", [255.0; 3])] {
        let i = shown("I", &format!(r##","size":700,"font":"Helvetica Neue","weight":700,"color":"{hex}""##));
        let b = ink(&i, 0.5);
        let p = i.px[(((b[1] + b[3]) / 2.0) as u32 * w + ((b[0] + b[2]) / 2.0) as u32) as usize];
        for c in 0..3 {
            let want = space(SDR).tf.encode(Transfer::Srgb.decode(rgb[c] / 255.0));
            assert!((p[c] as f64 - want).abs() < 2e-3 && p[3] == 1.0, "{hex}: {p:?}");
        }
    }
    // alignment: the edges or the middles of the lines stand under each other; position: all of it goes along
    let rows = |i: &Image, n: usize| -> Vec<[f32; 4]> {
        let used: Vec<u32> = (0..i.h).filter(|y| (0..i.w).any(|x| i.px[(y * i.w + x) as usize][3] > 0.5)).collect();
        let mut v: Vec<(u32, u32)> = vec![];
        for y in used {
            match v.last_mut() {
                Some(l) if l.1 == y => l.1 = y + 1,
                _ => v.push((y, y + 1)),
            }
        }
        assert_eq!(v.len(), n);
        let one = |(a, b): (u32, u32)| {
            let x = (0..i.w).filter(|x| (a..b).any(|y| i.px[(y * i.w + x) as usize][3] > 0.5));
            let (lo, hi) = x.fold((f32::MAX, 0.0f32), |(l, h), x| (l.min(x as f32), h.max(x as f32 + 1.0)));
            [lo, a as f32, hi, b as f32]
        };
        v.into_iter().map(one).collect()
    };
    let lines = |rest: &str| rows(&shown("HHHHHH\\nHH", &format!(r##","size":80,"font":"Helvetica Neue","weight":400{rest}"##)), 2);
    for (align, share) in [(0, 0.0), (1, 0.5), (2, 1.0)] {
        let l = lines(&format!(r##","align":{align}"##));
        let at = |r: &[f32; 4]| r[0] + (r[2] - r[0]) * share;
        near(at(&l[0]), at(&l[1]), 1.0, &format!("align {align}"));
        // and only there
        for other in [0.0, 0.5, 1.0].into_iter().filter(|o| *o != share) {
            let at = |r: &[f32; 4]| r[0] + (r[2] - r[0]) * other;
            assert!((at(&l[0]) - at(&l[1])).abs() > 50.0, "align {align}");
        }
        let far = lines(&format!(r##","align":{align},"position":[0.6,0.3]"##));
        for (a, b) in l.iter().zip(&far) {
            near(b[0] - a[0], 192.0, 1.0, "position, x");
            near(b[1] - a[1], -216.0, 1.0, "position, y");
        }
    }
    // tracking: thousandths of the size between letters, none behind the last
    let wide = |t: i32| {
        let b = ink(&shown("HHHHH", &format!(r##","size":100,"font":"Helvetica Neue","weight":400,"tracking":{t}"##)), 0.5);
        b[2] - b[0]
    };
    for t in [-50, 100, 400] {
        near(wide(t) - wide(0), 4.0 * t as f32 / 1000.0 * 100.0, 1.0, &format!("tracking {t}"));
    }
    // line spacing: so many times the size from line to line
    for n in [1.0, 1.3, 2.0, 3.0] {
        let l = rows(&shown("H\\nH\\nH", &format!(r##","size":80,"font":"Helvetica Neue","weight":400,"line_spacing":{n}"##)), 3);
        near(l[1][1] - l[0][1], 80.0 * n, 1.0, &format!("line spacing {n}"));
        near(l[2][1] - l[1][1], 80.0 * n, 1.0, &format!("line spacing {n}"));
    }
}
#[test]
fn layout_is_resolution_independent() {
    for json in [
        r##"{"text":"Sayram Lake 2026 赛里木湖的清晨，光是时间的笔触","size":66,"max_width":0.5,"shadow":1,"stroke_width":3}"##,
        r##"{"text":"DAY 01","size":52,"weight":700,"box":1,"tracking":80}"##,
    ] {
        let p = make(json);
        let (a, b) = (titles::measure_params(&p, Time::ZERO, 1920, 1080), titles::measure_params(&p, Time::ZERO, 3840, 2160));
        assert_eq!(a.lines.len(), b.lines.len());
        for (x, y) in a.lines.iter().zip(&b.lines) {
            near(x.rect.x * 2.0, y.rect.x, 0.05, "line x");
            near(x.baseline * 2.0, y.baseline, 0.05, "baseline");
            assert_eq!((x.start, x.end), (y.start, y.end));
        }
        // the 2160 picture reduced to 1080 equals the 1080 picture
        let (lo, hi) = (shot(&p, 2.0, 1920, 1080), shot(&p, 2.0, 3840, 2160));
        let (mut sum, mut worst, mut n) = (0.0f64, 0.0f32, 0.0f64);
        for y in 0..1080usize {
            for x in 0..1920usize {
                let a = lo.px[y * 1920 + x][3];
                let b: f32 =
                    [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|(i, j)| hi.px[(y * 2 + j) * 3840 + x * 2 + i][3]).sum::<f32>() * 0.25;
                if a > 0.0 || b > 0.0 {
                    sum += (a - b).abs() as f64;
                    n += 1.0;
                    worst = worst.max((a - b).abs());
                }
            }
        }
        assert!(sum / n < 0.003 && worst < 0.3, "{json} mean {} worst {worst}", sum / n);
    }
    // a portrait frame keeps the size relative to its shorter side
    let p = make(r##"{"text":"Pounce","size":100}"##);
    let (a, b) = (titles::measure_params(&p, Time::ZERO, 1920, 1080), titles::measure_params(&p, Time::ZERO, 1080, 1920));
    near(a.text.w, b.text.w, 0.01, "portrait");
}
#[test]
fn wrapping_respects_width_and_kinsoku() {
    let t = "光是时间的笔触，它在赛里木湖的清晨里慢慢展开。“我们走吧！”他说：（好的）于是大家都笑了。";
    for k in [0.25, 0.35, 0.5, 0.7, 0.9] {
        let p = make(&format!(r##"{{"text":"{t}","size":64,"max_width":{k}}}"##));
        let m = titles::measure_params(&p, Time::ZERO, 1920, 1080);
        assert_eq!(m.lines.iter().map(|l| &t[l.start..l.end]).collect::<String>(), t);
        for l in &m.lines {
            assert!(l.rect.w <= k * 1920.0 + 1.0);
            let s = &t[l.start..l.end];
            assert!(!"，。！”：）".contains(s.chars().next().unwrap()) && !"“（".contains(s.chars().last().unwrap()), "{s}");
        }
        if m.lines.len() > 1 {
            let (a, b) = m.lines.iter().fold((f32::INFINITY, 0.0f32), |a, l| (a.0.min(l.rect.w), a.1.max(l.rect.w)));
            assert!(a / b > 0.55, "balanced at {k}: {a} {b}");
        }
    }
}

// ------------------------------------------------------------------ animation
/// What a picture of a title may differ by: the same picture twice, moved by a part of a pixel, and every animation where it meets the title at rest.
#[test]
fn letters_come_to_rest_without_a_pop() {
    let (w, h) = (640u32, 360u32);
    let text = r##""text":"Lake 湖\nMorning","size":110,"align":0"##;
    let place = |dx: f32| make(&format!(r##"{{{text},"position":[{},0.5]}}"##, 0.2 + dx / w as f32));
    let of = |a: &Image, b: &Image| {
        let total: f64 = b.px.iter().map(|p| p[3] as f64).sum();
        let sum: f64 = a.px.iter().zip(&b.px).map(|(x, y)| (x[3] - y[3]).abs() as f64).sum();
        let most = a.px.iter().zip(&b.px).map(|(x, y)| (x[3] - y[3]).abs()).fold(0.0, f32::max);
        (sum / total, most * 255.0)
    };
    let rest = frame(&place(0.0), 1.5, 3.0, w, h, sdr());
    let floor = of(&frame(&place(0.0), 1.5, 3.0, w, h, sdr()), &rest);
    assert_eq!(floor, (0.0, 0.0), "the same picture twice");
    for dx in [0.05, 0.25, 1.0] {
        let d = of(&frame(&place(dx), 1.5, 3.0, w, h, sdr()), &rest);
        println!("moved by {dx} px: {:.4} of the ink, largest step {:.1} of 255", d.0, d.1);
    }
    // the two kinds of masks: for exactly the place of a letter, and for letters that move. A letter that does not move but could (a key says so) is
    // drawn from the second: what would be seen if one gave way to the other at once
    let mut could = place(0.0);
    could.set_keys(schemas::title(), "unit_opacity", vec![Keyframe::new(Time::ZERO, 100.0), Keyframe::new(Time::SECOND, 100.0)]).unwrap();
    let moving = frame(&could, 1.5, 3.0, w, h, sdr());
    let d = of(&moving, &rest);
    println!("the other masks: {:.4} of the ink, largest step {:.1} of 255", d.0, d.1);
    for (i, a) in schemas::TITLE_ANIMS.iter().enumerate().skip(1) {
        let p = make(&format!(r##"{{{text},"position":[0.2,0.5],"anim_in":{i},"anim_in_dur":1.0,"anim_out":{i},"anim_out_dur":1.0}}"##));
        let at = |t: f64| frame(&p, t, 3.0, w, h, sdr());
        let (x, y) = (of(&at(0.9999), &rest), of(&at(2.0001), &rest));
        println!("{:18} in {:.4} {:5.1}   out {:.4} {:5.1}", a.id, x.0, x.1, y.0, y.1);
        // a tenth of what a twentieth of a pixel makes, and less than a step of 8 bits
        assert!(x.0 < 0.002 && y.0 < 0.002 && x.1 < 1.0 && y.1 < 1.0, "{}: in {x:?}, out {y:?}", a.id);
    }
    // the last frames of a movement, at 60 a second: each differs less from the next than the one before it, down to nothing
    let p = make(&format!(r##"{{{text},"position":[0.2,0.5],"anim_in":2,"anim_in_dur":1.0}}"##));
    let steps: Vec<(f64, f32)> = (0..24)
        .map(|k| {
            let at = |k: i32| frame(&p, 0.75 + k as f64 / 60.0, 3.0, w, h, sdr());
            of(&at(k), &at(k + 1))
        })
        .collect();
    for (k, s) in steps.iter().enumerate() {
        println!("{:.3} s: {:.4} of the ink, largest step {:.1}", 0.75 + k as f64 / 60.0, s.0, s.1);
    }
    let pop = steps.windows(2).map(|s| s[1].0 - s[0].0).fold(0.0, f64::max);
    assert!(pop < 0.004, "a frame that moves more than the one before it by {pop}");
    let Some(dir) = sheets() else { return };
    // sixteen times: at rest, from the other masks, and eight times what is between them
    let (x0, y0, n, k) = (200usize, 150usize, 60usize, 10usize);
    let pick = |f: &dyn Fn(usize) -> f32| -> Vec<u8> {
        (0..n * k * n * k)
            .flat_map(|i| {
                let (x, y) = (x0 + i % (n * k) / k, y0 + i / (n * k) / k);
                let v = (f(y * w as usize + x).clamp(0.0, 1.0) * 255.0).round() as u8;
                [v, v, v, 255]
            })
            .collect()
    };
    let size = (n * k) as u32;
    let cells = vec![
        ("at rest".to_string(), pick(&|i| rest.px[i][3])),
        ("from the masks of letters that move".to_string(), pick(&|i| moving.px[i][3])),
        ("eight times the difference".to_string(), pick(&|i| 0.5 + 8.0 * (moving.px[i][3] - rest.px[i][3]))),
    ];
    sheet(&dir.join("pop.png"), &cells, 3, size, size);
}
#[test]
fn animation_is_continuous_on_screen() {
    let (w, h) = (640, 360);
    for (i, name) in
        ["none", "fade", "rise", "drop", "slide_left", "slide_right", "scale", "blur", "typewriter", "track_in", "wipe", "word_rise"]
            .iter()
            .enumerate()
            .skip(1)
    {
        for boxed in [false, true] {
            let p = make(&format!(
                r##"{{"text":"Lake 湖\nMorning","size":110,"box":{},"line":{},"align":0,"position":[0.2,0.5],"anim_in":{i},"anim_in_dur":1.0,"anim_out":{i},"anim_out_dur":1.0}}"##,
                boxed as u8, boxed as u8
            ));
            let at = |t: f64| frame(&p, t, 3.0, w, h, sdr());
            let rest = at(1.5);
            let total: f64 = rest.px.iter().map(|p| p[3] as f64).sum();
            let diff = |a: &Image, b: &Image| a.px.iter().zip(&b.px).map(|(x, y)| (x[3] - y[3]).abs() as f64).sum::<f64>() / total;
            // both ends of both animations meet the resting picture and nothing
            assert!(diff(&at(0.9999), &rest) < 0.02, "{name} in end {}", diff(&at(0.9999), &rest));
            assert!(diff(&at(2.0001), &rest) < 0.02, "{name} out start {}", diff(&at(2.0001), &rest));
            for t in [0.0005, 2.9995] {
                let left: f64 = at(t).px.iter().map(|p| p[3] as f64).sum::<f64>() / total;
                assert!(left < 0.02, "{name} at {t}: {left}");
            }
            // no pops: small steps in time are small steps on screen
            for base in [0.0, 2.0] {
                let mut last = at(base + 0.0005);
                for k in 1..=40 {
                    let t = base + k as f64 * 0.025 - 0.0005;
                    let cur = at(t);
                    let d = diff(&last, &cur);
                    // 25 ms steps of fast eases move edges by a few pixels; a pop of a whole line or box would exceed this
                    let lim = match *name {
                        "slide_left" | "slide_right" => 0.75,
                        "rise" | "drop" | "wipe" => 0.45,
                        _ => 0.3,
                    };
                    assert!(d < lim, "{name} boxed={boxed} t={t:.3}: {d}");
                    last = cur;
                }
            }
        }
    }
}
#[test]
fn blurred_glyphs_are_gaussian() {
    // one character: blur and opacity of the entrance are known functions of progress
    let (w, h) = (640u32, 360u32);
    let p = make(r##"{"text":"y","size":300,"anim_in":7,"anim_in_dur":1.0}"##);
    let em = 300.0 * 360.0 / 1080.0;
    for t in [0.05f32, 0.1, 0.2, 0.3, 0.45, 0.6, 0.75] {
        let sigma = 0.34 * (1.0 - t).powi(3) * em;
        let x = (t / 0.8).min(1.0);
        let alpha = x * x * (3.0 - 2.0 * x);
        // exact reference; a small blur is made from a larger picture, where a Gaussian of samples is one
        let n = if sigma < 2.0 { 4u32 } else { 1 };
        let (w, h, sigma) = (w * n, h * n, sigma * n as f32);
        let rest = frame(&p, 2.0, 4.0, w, h, sdr());
        let r = (4.0 * sigma).ceil() as i32;
        let k: Vec<f32> = (-r..=r).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
        let sum: f32 = k.iter().sum();
        let blur = |src: &[f32], dx: i32, dy: i32| -> Vec<f32> {
            (0..(w * h) as i32)
                .map(|o| {
                    let (x, y) = (o % w as i32, o / w as i32);
                    (-r..=r)
                        .map(|i| {
                            let (u, v) = (x + i * dx, y + i * dy);
                            if u >= 0 && v >= 0 && u < w as i32 && v < h as i32 {
                                src[(v * w as i32 + u) as usize] * k[(i + r) as usize]
                            } else {
                                0.0
                            }
                        })
                        .sum::<f32>()
                        / sum
                })
                .collect()
        };
        let a: Vec<f32> = rest.px.iter().map(|p| p[3]).collect();
        let want = blur(&blur(&a, 1, 0), 0, 1);
        let want: Vec<f32> = (0..(w / n * (h / n)) as usize)
            .map(|i| {
                let (x, y) = (i as u32 % (w / n) * n, i as u32 / (w / n) * n);
                (0..n * n).map(|k| want[((y + k / n) * w + x + k % n) as usize]).sum::<f32>() / (n * n) as f32
            })
            .collect();
        let got = frame(&p, t as f64, 4.0, w / n, h / n, sdr());
        let worst = got.px.iter().zip(&want).map(|(g, w)| (g[3] / alpha - w).abs()).fold(0.0, f32::max);
        println!("blur sigma {:.1} px: worst error {worst:.3}", sigma / n as f32);
        assert!(worst < 0.05, "t {t} sigma {sigma}: {worst}");
    }
}
#[test]
fn animation_depends_only_on_clip_time() {
    let p = make(r##"{"text":"Same 帧","size":100,"anim_in":7,"anim_in_dur":1.0,"shadow":1}"##);
    let a = frame(&p, 0.4, 4.0, 640, 360, sdr());
    titles::purge();
    let b = frame(&p, 0.4, 4.0, 640, 360, sdr());
    assert!(a.px == b.px, "bit-identical after dropping every cache");
}
#[test]
fn keyframed_size_is_smooth() {
    let mut p = make(r##"{"text":"Grow 大"}"##);
    let s = schemas::title();
    p.set_keys(s, "size", vec![Keyframe::new(Time::ZERO, 40.0), Keyframe::new(Time::SECOND, 160.0)]).unwrap();
    let mut last = 0.0;
    for k in 0..=20 {
        let t = k as f64 * 0.05;
        let img = titles::render_title(
            &gpu().main,
            &Request { params: &p, t: Time::from_secs(t), tau: t, dur: 4.0, w: 1280, h: 720, enc: sdr() },
        )
        .unwrap();
        let b = ink(&read_image(&gpu().main, &img, SDR).unwrap(), 0.5);
        let width = b[2] - b[0];
        let want = titles::measure_params(&p, Time::from_secs(t), 1280, 720).ink.w;
        near(width, want, 2.0, "keyframed width");
        assert!(width > last);
        last = width;
    }
}
#[test]
fn roll_and_crawl_move_at_constant_speed() {
    for (roll, axis) in [(1, 1usize), (2, 0)] {
        let p = make(&format!(r##"{{"text":"导演\n摄影\n剪辑","size":60,"roll":{roll}}}"##));
        let pos: Vec<f32> = (0..7)
            .map(|k| {
                let b = ink(&frame(&p, 3.5 + k as f64 * 0.5, 10.0, 1280, 720, sdr()), 0.5);
                (b[axis] + b[axis + 2]) * 0.5
            })
            .collect();
        let v: Vec<f32> = pos.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(v.iter().all(|x| *x < -10.0 && (x - v[0]).abs() < 1.6), "{roll} {v:?}");
        // nothing visible at the very start and end
        for t in [0.0, 10.0] {
            assert!(ink(&frame(&p, t, 10.0, 1280, 720, sdr()), 0.02)[0].is_infinite());
        }
    }
}

// ------------------------------------------------------------------ color and compositing
#[test]
fn swatches_are_colorimetric_in_every_output() {
    let px = |json: &str, enc: Encoding| {
        let i = frame(&make(json), 2.0, 4.0, 320, 180, enc);
        i.px[(90 * 320 + 160) as usize]
    };
    let full = |c: &str| {
        format!(r##"{{"text":"■","size":10,"color":"#ffffff00","box":1,"box_pad":[2000,2000],"box_radius":0,"box_color":"{c}"}}"##)
    };
    for (hex, rgb) in [
        ("#ffffff", [1.0, 1.0, 1.0]),
        ("#ff9e33", [1.0, 158.0 / 255.0, 51.0 / 255.0]),
        ("#204080", [32.0 / 255.0, 64.0 / 255.0, 128.0 / 255.0]),
    ] {
        let lin = [0, 1, 2].map(|i| Transfer::Srgb.decode(rgb[i]));
        for id in ["rec709", "srgb", "display-p3", "p3d65-g26", "rec2020", "pq", "hlg"] {
            let sp = space(id);
            for paper in [203.0f32, 120.0] {
                let l = Gamut::Rec709.to(sp.gamut).apply(lin);
                let want = match sp.tf {
                    Transfer::Pq => l.map(|x| nits_to_pq(x * paper as f64)),
                    Transfer::Hlg => hlg_scene(l.map(|x| x * paper as f64), 1000.0, sp.gamut.luma()).map(hlg_oetf),
                    t => l.map(|x| t.encode(x)),
                };
                let got = px(&full(hex), Encoding::new(sp, paper, 1000.0));
                for c in 0..3 {
                    assert!((got[c] as f64 - want[c]).abs() < 1.5e-3, "{hex} {id} {paper}: {got:?} {want:?}");
                }
                assert!((got[3] - 1.0).abs() < 1e-3);
            }
        }
    }
}
#[test]
fn edges_do_not_fringe() {
    // plain text: every antialiased pixel is the fill color times coverage
    let i = shot(&make(r##"{"text":"Sayram 湖","size":90,"color":"#ff8000","anim_in":7}"##), 2.0, 960, 540);
    let want = Encoding::new(space(SDR), 203.0, 100.0).swatch([1.0, 128.0 / 255.0, 0.0, 1.0]);
    let mut partial = 0;
    for p in &i.px {
        if p[3] > 0.02 {
            partial += (p[3] < 0.98) as u32;
            for c in 0..3 {
                assert!((p[c] - want[c] * p[3]).abs() < 2e-3, "{p:?}");
            }
        }
    }
    assert!(partial > 500);
    // fill over stroke: inside the outline alpha stays 1 (no background bleeding at the joint), colors stay on the fill-stroke segment
    let i = shot(&make(r##"{"text":"Sayram 湖","size":90,"color":"#ffffff","stroke_width":6,"stroke_color":"#000000"}"##), 2.0, 960, 540);
    let mut joint = 0;
    for y in 2..538usize {
        for x in 2..958usize {
            let p = i.px[y * 960 + x];
            assert!((p[0] - p[1]).abs() < 1e-4 && (p[1] - p[2]).abs() < 1e-4);
            if p[0] > 0.05 && p[0] < 0.95 {
                assert!(p[3] > 0.97, "{x} {y} {p:?}");
                joint += 1;
            }
        }
    }
    assert!(joint > 500);
}
#[test]
fn emoji_keep_their_colors() {
    let i = shot(&make(r##"{"text":"🟥🟩🟦","size":120}"##), 2.0, 1280, 720);
    let b = ink(&i, 0.5);
    let y = ((b[1] + b[3]) * 0.5) as usize;
    let at = |f: f32| i.px[y * 1280 + (b[0] + (b[2] - b[0]) * f) as usize];
    let (r, g, bl) = (at(1.0 / 6.0), at(0.5), at(5.0 / 6.0));
    assert!(r[0] > 0.7 && r[1] < 0.4 && g[1] > g[0] && g[1] > g[2] && bl[2] > 0.7 && bl[0] < 0.5, "{r:?} {g:?} {bl:?}");
    let (f, t) = (Face::ui(400, 20.0), i.px.iter().filter(|p| p[3] > 0.5).count());
    assert!(t > 10_000 && !f.is_color());
    // every encoding shows the light that the swatch of the same color makes, whatever the display
    let p = make(r##"{"text":"⬜🟧🟪","size":160}"##);
    let of = |id: &str, peak: f32| frame(&p, 2.0, 4.0, 640, 360, Encoding::new(space(id), 203.0, peak));
    let srgb = of("srgb", 100.0);
    for (id, peak) in [("rec709", 100.0), ("pq", 1000.0), ("hlg", 1000.0), ("hlg", 400.0), ("hlg", 4000.0)] {
        let (e, i) = (Encoding::new(space(id), 203.0, peak), of(id, peak));
        let mut n = 0;
        for (a, b) in srgb.px.iter().zip(&i.px).filter(|x| x.0[3] > 0.999).step_by(7) {
            let w = e.swatch(*a);
            n += 1;
            assert!((0..3).all(|c| (w[c] - b[c]).abs() < 4e-3), "{id} {peak}: {a:?} became {b:?} instead of {w:?}");
        }
        assert!(n > 500);
    }
}

///  A-50: the last key of a shrinking title shows what a still title of that size shows.
#[test]
fn keyframed_sizes_keep_their_ink() {
    let (w, h) = (960u32, 540u32);
    let ink = |i: &Image| i.px.iter().map(|p| p[3] as f64).sum::<f64>();
    // faces without optical sizes: the letterforms are the same at every size
    for font in ["Helvetica Neue", "Menlo"] {
        for extra in ["", r##","stroke_width":3,"stroke_color":"#000000""##] {
            for (big, small) in [(60.0, 24.0), (200.0, 24.0), (400.0, 24.0), (400.0, 12.0), (1200.0, 10.0)] {
                let base = format!(r##"{{"text":"The quick brown fox","font":"{font}","max_width":4{extra}}}"##);
                let mut still = make(&base);
                still.set_f(schemas::title(), "size", small).unwrap();
                // the stroke belongs to the largest size and shrinks with it
                let stroke = still.get(schemas::title(), schemas::tt::STROKE_WIDTH, Time::ZERO)[0];
                still.set_f(schemas::title(), "stroke_width", stroke * small / big).unwrap();
                let mut anim = make(&base);
                let key = |t: f64, v: f32| Keyframe::new(Time::from_secs(t), v);
                anim.set_keys(schemas::title(), "size", vec![key(0.0, big), key(2.0, small)]).unwrap();
                let at = |p: &ParamSet, k: i32| {
                    let mut p = p.clone();
                    p.set(schemas::title(), "position", [0.5 + k as f32 * 0.1 / w as f32, 0.5, 0.0, 0.0], None).unwrap();
                    ink(&frame(&p, 3.0, 4.0, w, h, sdr()))
                };
                let mean = |p: &ParamSet| (0..8).map(|k| at(p, k)).sum::<f64>() / 8.0;
                let (a, b) = (mean(&still), mean(&anim));
                let truth = ink(&frame(&still, 3.0, 4.0, w * 4, h * 4, sdr())) / 16.0;
                // letters that share a pixel both cover it: no case needs a limit of its own
                eprintln!("{font:16} {big} -> {small}: {:.4} of the ink, a still title {:.4}", b / truth, a / truth);
                let ok = b > a * 0.995 && b > truth * 0.985 && b < truth * 1.01;
                assert!(
                    ok,
                    "{font} {extra} {big} -> {small}: {:.1} % of the ink, a still title {:.1} %",
                    b / truth * 100.0,
                    a / truth * 100.0
                );
                let spread = |p: &ParamSet, m: f64| (0..8).map(|k| (at(p, k) / m - 1.0).abs()).fold(0.0, f64::max);
                let (s, t) = (spread(&still, a), spread(&anim, b));
                // letters five pixels high shimmer as still titles do, whatever they are made from
                assert!(
                    small < 12.0 || t < (s * 1.25).max(0.004),
                    "{font} {extra} {big} -> {small}: flickers by {:.2} % (still title {:.2} %)",
                    t * 100.0,
                    s * 100.0
                );
            }
        }
    }
}

/// Fonts with optical sizes: a keyframed title has the letterforms and the spacing of the size that is shown, changes them without jumps, and
/// at a key is what a still title of that size is.
#[test]
fn keyframed_sizes_have_the_letterforms_of_their_size() {
    let sc = schemas::title();
    let (w, h) = (1920u32, 1080u32);
    let key = |t: f64, v: f32| Keyframe::new(Time::from_secs(t), v);
    let base = |font: &str, text: &str, size: f32| {
        let mut p = make(&format!(r##"{{"text":"{text}","font":"{font}","max_width":4}}"##));
        p.set_f(sc, "size", size).unwrap();
        p
    };
    let width = |p: &ParamSet, t: f64| titles::measure_params(p, Time::from_secs(t), w, h).text.w as f64;
    let ink = |p: &ParamSet, t: f64| frame(p, t, 4.0, w, h, sdr()).px.iter().map(|p| p[3] as f64).sum::<f64>();
    let mut optical = 0;
    for font in ["", "New York", "Helvetica Neue"] {
        for text in ["The quick brown fox", "敏捷的狐狸 fox 2026"] {
            for (a, b) in [(12.0f32, 120.0f32), (400.0, 18.0), (20.0, 60.0)] {
                let mut p = base(font, text, a);
                p.set_keys(sc, "size", vec![key(0.0, a), key(2.0, b)]).unwrap();
                let size = |t: f64| p.get(sc, schemas::tt::SIZE, Time::from_secs(t))[0];
                let rel = |t: f64| width(&p, t) / size(t) as f64;
                let still = |s: f32| width(&base(font, text, s), 0.0) / s as f64;
                optical += ((still(a) / still(b) - 1.0).abs() > 0.02) as u32;
                // at the keys it is the still title, in between close to one
                for t in [0.0, 2.0] {
                    assert!((rel(t) / still(size(t)) - 1.0).abs() < 1e-4, "{font} {a} -> {b} at {t}: {} {}", rel(t), still(size(t)));
                    let (x, y) = (ink(&p, t), ink(&base(font, text, size(t)), t));
                    assert!((x / y - 1.0).abs() < 0.012, "{font} {a} -> {b} at {t}: {:.1} % of the ink", x / y * 100.0);
                }
                let mut last = rel(0.0);
                let (lo, hi) = (still(a).min(still(b)), still(a).max(still(b)));
                for i in 1..=400 {
                    let t = i as f64 / 200.0;
                    let r = rel(t);
                    // as steep as the fonts themselves are at their steepest, spread over a step where they jump
                    let free = 0.002 + 0.5 * (size(t) as f64 / size(t - 0.005) as f64).ln().abs();
                    assert!((r / last - 1.0).abs() < free && r > lo * 0.997 && r < hi * 1.003, "{font} {a} -> {b}: {last} then {r} at {t}");
                    // the system font for Chinese changes its spacing by 3 % between 19 and 20 points
                    let tol = if font.is_empty() && !text.is_ascii() { 0.025 } else { 0.008 };
                    if i % 20 == 0 {
                        assert!((r / still(size(t)) - 1.0).abs() < tol, "{font} {text} at {}: {r} instead of {}", size(t), still(size(t)));
                    }
                    last = r;
                }
            }
        }
    }
    assert!(optical >= 8, "the fonts of this system have optical sizes: {optical}");
    // ink grows steadily through all the changes of masks
    let mut p = base("", "The quick brown fox", 12.0);
    p.set_keys(sc, "size", vec![key(0.0, 14.0), key(4.0, 70.0)]).unwrap();
    let mut last: Option<f64> = None;
    for i in 0..=120 {
        let t = i as f64 / 30.0;
        let s = p.get(sc, schemas::tt::SIZE, Time::from_secs(t))[0] as f64;
        let v = ink(&p, t) / s.powi(2);
        if let Some(l) = last {
            assert!((v / l - 1.0).abs() < 0.02, "size {s}: {l} then {v}");
        }
        last = Some(v);
    }
}

// ------------------------------------------------------------------ place
/// Widescreen, vertical, square and portrait feed frames.
const FRAMES: [(u32, u32); 4] = [(1920, 1080), (1080, 1920), (1080, 1080), (1080, 1350)];
const CUES: [&str; 4] = [
    "字幕",
    "竖屏字幕需要在安全区内自动换行，不能超出画面边缘。",
    "Two lines\nof English",
    "一行长一些的字幕，看它在不同画幅里怎样换行，以及标题是否让开了足够的空间，不管有几行。",
];
/// A lower third at 1..4 s of `preset`, and subtitles of one second each from `cues`.
fn stage(size: (u32, u32), preset: &str, cues: &[&str]) -> (Project, Sequence, Clip) {
    let mut p = Project::default();
    let mut gen_params = titles::preset(preset).unwrap();
    gen_params.set_text("text", "瀑布之下\nBehind the Falls");
    let third =
        Clip { id: p.new_id(), kind: ClipKind::Title, start: Time::SECOND, dur: Time::SECOND * 3, gen_params, ..Default::default() };
    let mut sub = Track { id: p.new_id(), kind: TrackKind::Subtitle, ..Default::default() };
    for (i, t) in cues.iter().enumerate() {
        let mut gen_params = ParamSet::default();
        gen_params.set_text("text", t);
        let c = Clip {
            id: p.new_id(),
            kind: ClipKind::Title,
            start: Time::SECOND * i as i64,
            dur: Time::SECOND,
            gen_params,
            ..Default::default()
        };
        sub.clips.push(std::sync::Arc::new(c));
    }
    let mut s = Sequence { width: size.0, height: size.1, rate: FrameRate::new(25, 1), ..Default::default() };
    s.video.push(track(&mut p, TrackKind::Video, third.clone()));
    s.subs.push(std::sync::Arc::new(sub));
    (p, s, third)
}
fn rects(s: &Sequence, c: &Clip) -> Vec<Rect> {
    let b = titles::measure(s, c, c.start + c.dur / 2, s.width, s.height);
    b.background.iter().chain(&b.accent).chain(&[b.ink]).copied().collect()
}
fn apart(a: &Rect, b: &Rect, gap: f32) -> bool {
    a.x + a.w + gap <= b.x || b.x + b.w + gap <= a.x || a.y + a.h + gap <= b.y || b.y + b.h + gap <= a.y
}
#[test]
fn titles_and_subtitles_keep_clear_of_each_other() {
    for size in FRAMES {
        for preset in ["lower_third", "location", "typewriter", "subtitle"] {
            let (_, s, third) = stage(size, preset, &CUES);
            let safe = titles::title_safe(size.0 as f32 / size.1 as f32);
            let inside = |r: &Rect, what: &str| {
                let ok = r.x >= safe[0] * size.0 as f32 - 1.0
                    && r.y >= safe[1] * size.1 as f32 - 1.0
                    && r.x + r.w <= safe[2] * size.0 as f32 + 1.0
                    && r.y + r.h <= safe[3] * size.1 as f32 + 1.0;
                assert!(ok, "{size:?} {preset}: {what} at {r:?} leaves the safe area");
            };
            for a in rects(&s, &third) {
                inside(&a, "title");
                for cue in &s.subs[0].clips {
                    for b in rects(&s, cue) {
                        inside(&b, "subtitle");
                        // the first subtitle has gone when the title comes
                        assert!(cue.end() <= third.start || apart(&a, &b, 4.0), "{size:?} {preset}: {a:?} touches {b:?} of {:?}", cue.name);
                    }
                }
            }
            // the same place at every moment of it, and what the handles show
            let at = |t: f64| titles::measure(&s, &third, Time::from_secs(t), size.0, size.1);
            let b = at(1.0);
            assert!((1..=30).all(|i| at(1.0 + i as f64 * 0.1).anchor == b.anchor));
            let own = third.gen_params.get(schemas::title(), schemas::tt::POSITION, Time::ZERO);
            let param = vec2(own[0] * size.0 as f32, own[1] * size.1 as f32);
            assert!((b.anchor - param - b.moved).len() < 0.05, "{:?} {:?} {:?}", b.anchor, param, b.moved);
        }
    }
}
#[test]
fn titles_move_only_when_they_have_to() {
    let moved = |s: &Sequence, c: &Clip| titles::measure(s, c, c.start, s.width, s.height).moved;
    let none = Vec2::default();
    // nothing to avoid in a widescreen frame: exactly where the preset says
    let (_, s, third) = stage((1920, 1080), "lower_third", &[]);
    assert_eq!(moved(&s, &third), none);
    // a short subtitle in the middle does not reach a name at the left
    let (_, s, third) = stage((1920, 1080), "lower_third", &["字幕", "字幕", "字幕"]);
    assert_eq!(moved(&s, &third), none);
    // one that fills the line does
    let long = ["", "一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十一二三四", "短"];
    let (_, s, third) = stage((1920, 1080), "lower_third", &long);
    assert!(moved(&s, &third).y < -20.0 && moved(&s, &third).x == 0.0);
    // a subtitle that is not on screen, a hidden or disabled one, and one at the top are no reason
    let change = |f: &dyn Fn(&mut Track)| {
        let mut s = s.clone();
        f(std::sync::Arc::make_mut(&mut s.subs[0]));
        moved(&s, &third)
    };
    assert_eq!(change(&|t| t.muted = true), none);
    assert_eq!(change(&|t| t.clips.iter_mut().for_each(|c| std::sync::Arc::make_mut(c).start += Time::SECOND * 60)), none);
    assert_eq!(change(&|t| t.clips.iter_mut().for_each(|c| std::sync::Arc::make_mut(c).enabled = false)), none);
    assert_eq!(change(&|t| t.style = make(r##"{"valign":0,"position":[0.5,0.06]}"##)), none);
    assert!(change(&|_| ()).y < -20.0);
    // somebody's own place is kept: moved, or keyframed
    for json in
        [r##"{"position":[0.07,0.9]}"##, r##"{"position":{"keys":[{"t":0,"v":[0.07,0.88]},{"t":1,"v":[0.2,0.88]}]}}"##, r##"{"align":2}"##]
    {
        let mut c = third.clone();
        set(&mut c.gen_params, json);
        let mut s = s.clone();
        s.video[0] = std::sync::Arc::new(Track { clips: vec![std::sync::Arc::new(c.clone())], ..(*s.video[0]).clone() });
        assert_eq!(moved(&s, &c), none, "{json}");
    }
    // no room at all: it stays in the frame
    let (_, s, third) = stage((1080, 1080), "lower_third", &["", &"占满整个画面的字幕\n".repeat(16)]);
    let b = titles::measure(&s, &third, third.start, 1080, 1080);
    assert!(b.text.y >= 0.04 * 1080.0 && b.text.y + b.text.h <= 1080.0, "{:?}", b.text);
    // subtitles with a place of their own keep it in every frame
    let (_, mut s, _) = stage((1080, 1920), "lower_third", &CUES);
    assert!((titles::measure(&s, &s.subs[0].clips[0], Time::ZERO, 1080, 1920).anchor.y / 1920.0 - 0.76).abs() < 1e-3);
    std::sync::Arc::make_mut(&mut s.subs[0]).style = make(r##"{"position":[0.5,0.93]}"##);
    assert!((titles::measure(&s, &s.subs[0].clips[0], Time::ZERO, 1080, 1920).anchor.y / 1920.0 - 0.93).abs() < 1e-3);
}
#[test]
fn rendered_titles_and_subtitles_share_no_pixel() {
    for size in FRAMES {
        let (mut p, s, third) = stage(size, "lower_third", &CUES);
        let (cue, w, h) = (s.subs[0].clips[1].id, size.0 / 2, size.1 / 2);
        let sid = p.add_sequence(s);
        let p = std::sync::Arc::new(p);
        let s = p.seq(sid).unwrap().clone();
        let shot = |only: Id| {
            let o = RenderOpts { only: Some(only), ..RenderOpts::new(w, h) };
            render_image(&gpu().main, &Plan::build(&p, &s, Time::from_secs(1.96), &o), &|_: &Need| None).unwrap().0
        };
        let lit = |i: &Image| i.px.iter().map(|p| p[0].max(p[1]).max(p[2]) > 0.2).collect::<Vec<_>>();
        let (a, b) = (lit(&shot(third.id)), lit(&shot(cue)));
        assert!(a.iter().filter(|x| **x).count() > 300 && b.iter().filter(|x| **x).count() > 300, "{size:?}: both are there");
        assert!(a.iter().zip(&b).all(|(a, b)| !(a & b)), "{size:?}: they overlap");
    }
}
#[test]
fn a_title_over_many_subtitles_looks_at_them_once() {
    let cues: Vec<String> = (0..1500).map(|i| format!("第 {i} 条字幕")).collect();
    let (_, mut s, mut third) = stage((1920, 1080), "lower_third", &cues.iter().map(String::as_str).collect::<Vec<_>>());
    third.dur = Time::SECOND * 1500;
    s.video[0] = std::sync::Arc::new(Track { clips: vec![std::sync::Arc::new(third.clone())], ..(*s.video[0]).clone() });
    let one = |n: usize| {
        let t = std::time::Instant::now();
        (0..n).for_each(|_| drop(titles::params(&s, &third)));
        t.elapsed().as_secs_f64() / n as f64
    };
    let first = one(1);
    let next = one(200);
    assert!(next < 2e-4 && next < first / 20.0, "first {first}, then {next} s");
}

// ------------------------------------------------------------------ through the renderer
fn project(out: &str, f: impl FnOnce(&mut Project, &mut Sequence)) -> (ProjectRef, SequenceRef) {
    let mut p = Project::default();
    p.color.output = out.into();
    p.color.peak_nits = 1000.0;
    let mut s = Sequence { width: 1280, height: 720, rate: FrameRate::new(25, 1), ..Default::default() };
    f(&mut p, &mut s);
    let id = p.add_sequence(s);
    let p = std::sync::Arc::new(p);
    let s = p.seq(id).unwrap().clone();
    (p, s)
}
fn title_clip(p: &mut Project, json: &str) -> Clip {
    Clip { id: p.new_id(), kind: ClipKind::Title, dur: Time::SECOND * 4, gen_params: make(json), ..Default::default() }
}
fn track(p: &mut Project, kind: TrackKind, c: Clip) -> TrackRef {
    std::sync::Arc::new(Track { id: p.new_id(), kind, clips: vec![std::sync::Arc::new(c)], ..Default::default() })
}
fn render(p: &ProjectRef, s: &SequenceRef, t: f64) -> Image {
    render_image(&gpu().main, &Plan::build(p, s, Time::from_secs(t), &RenderOpts::new(1280, 720)), &|_: &Need| None).unwrap().0
}
#[test]
fn titles_reach_the_composite_in_sdr_and_hdr() {
    // a full-frame white box: its code value in the composite is SDR white in every output
    let json = r##"{"text":"x","color":"#00000000","box":1,"box_pad":[3000,3000],"box_color":"#ffffff"}"##;
    for (out, want) in [("rec709", 1.0), ("display-p3", 1.0), ("pq", nits_to_pq(203.0)), ("hlg", 0.75)] {
        let (p, s) = project(out, |p, s| {
            let c = title_clip(p, json);
            let t = track(p, TrackKind::Video, c);
            s.video.push(t)
        });
        let px = render(&p, &s, 2.0).px[360 * 1280 + 640];
        for c in 0..3 {
            assert!((px[c] as f64 - want).abs() < 4e-3, "{out} {px:?} want {want}");
        }
    }
    // paper white scales titles in HDR
    let (p, s) = project("pq", |p, s| {
        p.color.paper_white = 100.0;
        let c = title_clip(p, json);
        let t = track(p, TrackKind::Video, c);
        s.video.push(t)
    });
    let px = render(&p, &s, 2.0).px[360 * 1280 + 640];
    assert!((px[0] as f64 - nits_to_pq(100.0)).abs() < 4e-3, "{px:?}");
}
#[test]
fn subtitles_inherit_the_track_style() {
    let (p, s) = project("rec709", |p, s| {
        let c = title_clip(p, r##"{"text":"字幕"}"##);
        let mut t = (*track(p, TrackKind::Subtitle, c)).clone();
        t.style = make(r##"{"size":80,"color":"#ff0000"}"##);
        s.subs.push(std::sync::Arc::new(t));
    });
    let c = s.subs[0].clips[0].clone();
    let m = titles::params(&s, &c);
    let v = |id: &str| m.value(schemas::title(), id, Time::ZERO);
    // clip text, track size and color, built-in position and outline
    assert_eq!((m.text("text"), v("size")[0], v("color")), ("字幕", 80.0, [1.0, 0.0, 0.0, 1.0]));
    assert_eq!((v("position")[1], v("stroke_width")[0]), (0.93, 2.5));
    let i = render(&p, &s, 1.0);
    let b = ink(&Image { px: i.px.iter().map(|p| [0.0, 0.0, 0.0, p[0]]).collect(), ..i.clone() }, 0.5);
    let m = titles::measure(&s, &c, Time::SECOND, 1280, 720);
    near((b[0] + b[2]) * 0.5, 640.0, 3.0, "centred");
    assert!(b[1] > 720.0 * 0.82 && b[3] < 720.0 * 0.95 && (b[3] - m.ink.b()).abs() < 2.5, "{b:?} {:?}", m.ink);
    // the same clip on a video track has none of this
    let mut free = s.clone();
    std::sync::Arc::make_mut(&mut free).subs.clear();
    assert_eq!(titles::params(&free, &c).value(schemas::title(), "size", Time::ZERO)[0], 72.0);
}
#[test]
fn empty_text_is_transparent() {
    for t in ["", "   ", "\n\n"] {
        let mut p = ParamSet::default();
        p.set_text("text", t);
        p.set_f(schemas::title(), "box", 1.0).unwrap();
        let i = shot(&p, 1.0, 64, 36);
        assert!(i.px.iter().all(|p| p[3] == 0.0));
        assert!(titles::measure_params(&p, Time::ZERO, 64, 36).lines.is_empty());
    }
}

// ------------------------------------------------------------------ contact sheets
fn sheets() -> Option<std::path::PathBuf> {
    std::env::var_os("POUNCE_SHEETS").map(Into::into)
}
/// Procedural photo-like backgrounds (display encoded).
fn background(dark: bool, u: f32, v: f32) -> [f32; 3] {
    let n = |x: f32, y: f32| ((x * 12.9898 + y * 78.233).sin() * 43758.547).fract().abs();
    let hills = |x: f32, s: f32, o: f32| 0.5 + 0.12 * (x * s + o).sin() + 0.06 * (x * s * 2.7 + o * 1.7).sin();
    let mut c = if dark {
        [0.05 + 0.10 * (1.0 - v), 0.07 + 0.11 * (1.0 - v), 0.13 + 0.16 * (1.0 - v)]
    } else {
        [0.62 + 0.30 * (1.0 - v), 0.74 + 0.20 * (1.0 - v), 0.86 + 0.12 * (1.0 - v)]
    };
    for (k, (s, o, d)) in [(5.0, 0.3, 0.0), (7.0, 2.1, 0.14), (11.0, 4.0, 0.27)].into_iter().enumerate() {
        if v > hills(u, s, o) + d {
            let f = 1.0 - 0.25 * k as f32;
            c = if dark { [0.10 * f, 0.12 * f, 0.15 * f] } else { [0.50 * f + 0.15, 0.62 * f + 0.1, 0.55 * f + 0.1] };
        }
    }
    let sun = ((u - 0.72) * 1.78).hypot(v - 0.26);
    let g = (-sun * sun * 30.0).exp() * if dark { 0.55 } else { 0.5 };
    let grain = (n(u * 913.0, v * 577.0) - 0.5) * 0.012;
    [c[0] + g + grain, c[1] + g * 0.82 + grain, c[2] + g * 0.55 + grain].map(|x| x.clamp(0.0, 1.0))
}
fn backdrop(w: u32, h: u32, dark: bool) -> std::sync::Arc<Vec<[f32; 3]>> {
    type Key = (u32, u32, bool);
    static C: std::sync::Mutex<Vec<(Key, std::sync::Arc<Vec<[f32; 3]>>)>> = std::sync::Mutex::new(vec![]);
    let mut c = C.lock().unwrap();
    if let Some(e) = c.iter().find(|e| e.0 == (w, h, dark)) {
        return e.1.clone();
    }
    let v: Vec<[f32; 3]> =
        (0..h).flat_map(|y| (0..w).map(move |x| background(dark, (x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32))).collect();
    c.push(((w, h, dark), std::sync::Arc::new(v)));
    c.last().unwrap().1.clone()
}
/// Composite over a backdrop in the display encoding, as sRGB bytes.
fn over(img: &Image, dark: bool) -> Vec<u8> {
    let b = backdrop(img.w, img.h, dark);
    let lut: Vec<u8> = (0..4096)
        .map(|i| (Transfer::Srgb.encode(Transfer::Gamma24.decode(i as f64 / 4095.0)).clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    img.px
        .iter()
        .zip(b.iter())
        .flat_map(|(p, b)| {
            [0, 1, 2, 3].map(|c| if c == 3 { 255 } else { lut[((p[c] + b[c] * (1.0 - p[3])).clamp(0.0, 1.0) * 4095.0 + 0.5) as usize] })
        })
        .collect()
}
fn half(px: &[u8], w: u32, h: u32, k: u32) -> Vec<u8> {
    let (dw, dh) = (w / k, h / k);
    let mut o = Vec::with_capacity((dw * dh * 4) as usize);
    for y in 0..dh {
        for x in 0..dw {
            for c in 0..4 {
                let mut s = 0u32;
                for j in 0..k {
                    for i in 0..k {
                        s += px[(((y * k + j) * w + x * k + i) * 4 + c) as usize] as u32;
                    }
                }
                o.push(((s + k * k / 2) / (k * k)) as u8);
            }
        }
    }
    o
}
fn sheet(path: &std::path::Path, cells: &[(String, Vec<u8>)], cols: u32, cw: u32, ch: u32) {
    let rows = (cells.len() as u32).div_ceil(cols);
    let (gap, cap) = (8, 20);
    let mut c = Canvas::new(cols * (cw + gap) + gap, rows * (ch + cap + gap) + gap, [0.11, 0.11, 0.12, 1.0]);
    let face = Face::ui(500, 12.0);
    for (i, (_, px)) in cells.iter().enumerate() {
        let (x, y) = (gap + (i as u32 % cols) * (cw + gap), gap + (i as u32 / cols) * (ch + cap + gap));
        c.blit(x as i32, (y + cap) as i32, cw, ch, px);
    }
    c.draw(|p| {
        for (i, (l, _)) in cells.iter().enumerate() {
            let (x, y) = (gap + (i as u32 % cols) * (cw + gap), gap + (i as u32 / cols) * (ch + cap + gap));
            p.text(l, x as f32 + 2.0, y as f32 + 14.0, &face, [0.8, 0.8, 0.82, 1.0], 0.0);
        }
    });
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, pn_media::encode_image(&c.image(), pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
}
/// w×h crop of a w0-wide RGBA8 image centred on a point.
fn crop(px: &[u8], w0: u32, h0: u32, cx: f32, cy: f32, w: u32, h: u32) -> Vec<u8> {
    let x0 = ((cx - w as f32 * 0.5) as i32).clamp(0, (w0 - w) as i32) as u32;
    let y0 = ((cy - h as f32 * 0.5) as i32).clamp(0, (h0 - h) as i32) as u32;
    (0..h).flat_map(|y| px[(((y0 + y) * w0 + x0) * 4) as usize..(((y0 + y) * w0 + x0 + w) * 4) as usize].to_vec()).collect()
}
#[test]
fn contact_sheets() {
    let Some(dir) = sheets() else { return };
    // titles and subtitles in every frame shape, with and without a subtitle
    let mut place = vec![];
    for (w, h) in FRAMES {
        for cues in [&CUES[..], &[]] {
            let (mut p, q, _) = stage((w, h), "lower_third", cues);
            let id = p.add_sequence(q);
            let p = std::sync::Arc::new(p);
            let k = 640.0 / w.max(h) as f32;
            let (cw, ch) = ((w as f32 * k) as u32 & !1, (h as f32 * k) as u32 & !1);
            let plan = Plan::build(&p, p.seq(id).unwrap(), Time::from_secs(1.96), &RenderOpts::new(cw, ch));
            let i = render_image(&gpu().main, &plan, &|_: &Need| None).unwrap().0;
            // centred in a square cell
            let mut cell = vec![28u8; 640 * 640 * 4];
            let (x0, y0) = ((640 - cw as usize) / 2, (640 - ch as usize) / 2);
            for (n, px) in i.px.iter().enumerate() {
                let o = ((y0 + n / cw as usize) * 640 + x0 + n % cw as usize) * 4;
                for c in 0..3 {
                    cell[o + c] = (px[c].clamp(0.0, 1.0) * 200.0 + 55.0) as u8;
                }
                cell[o + 3] = 255;
            }
            place.push((format!("{w}x{h}"), cell));
        }
    }
    sheet(&dir.join("place.png"), &place, 4, 640, 640);
    // every preset at rest, dark and bright
    let mut rest = vec![];
    for p in TITLE_PRESETS {
        let ps = titles::preset(p.id).unwrap();
        let img = shot(&ps, 2.0, 1920, 1080);
        for dark in [true, false] {
            rest.push((format!("{} — {}", p.id, if dark { "dark" } else { "bright" }), half(&over(&img, dark), 1920, 1080, 3)));
        }
    }
    sheet(&dir.join("presets_rest.png"), &rest, 2, 640, 360);
    // 1:1 crops at UHD
    let mut zoom = vec![];
    for p in TITLE_PRESETS {
        let ps = titles::preset(p.id).unwrap();
        let img = shot(&ps, 2.0, 3840, 2160);
        let b = titles::measure_params(&ps, Time::ZERO, 3840, 2160);
        let (cx, cy) = (b.outer.cx(), b.outer.cy());
        let dark = p.id.len() % 2 == 0;
        zoom.push((format!("{} 1:1 UHD", p.id), crop(&over(&img, dark), 3840, 2160, cx, cy, 640, 300)));
    }
    sheet(&dir.join("presets_zoom.png"), &zoom, 2, 640, 300);
    // every preset over time
    let times = [0.12, 0.28, 0.45, 0.7, 2.0, 3.6, 3.75, 3.9];
    let mut anim = vec![];
    for p in TITLE_PRESETS {
        let ps = titles::preset(p.id).unwrap();
        for t in times {
            anim.push((format!("{} t={t}", p.id), half(&over(&shot(&ps, t, 1920, 1080), p.id.len() % 2 == 0), 1920, 1080, 6)));
        }
    }
    sheet(&dir.join("presets_anim.png"), &anim, 8, 320, 180);
    // styles
    let mut st = vec![];
    for (name, dark, json) in [
        (
            "outline only",
            true,
            r##"{"text":"OUTLINE","size":190,"weight":800,"color":"#ffffff00","stroke_width":4,"stroke_color":"#ffd23f"}"##,
        ),
        (
            "thick stroke + soft shadow",
            false,
            r##"{"text":"赛里木湖\nSayram Lake","size":120,"weight":800,"color":"#ffe14d","stroke_width":9,"stroke_color":"#1b2a52","shadow":1,"shadow_offset":[0,10],"shadow_blur":30,"shadow_color":"#000000b0"}"##,
        ),
        ("italic CJK + Latin", true, r##"{"text":"Italic 斜体 Titles","size":110,"italic":1,"weight":500}"##),
        (
            "emoji + stroke + shadow",
            false,
            r##"{"text":"Trip 🏔️🚙 新疆 👨‍👩‍👧","size":110,"stroke_width":5,"stroke_color":"#ffffff","color":"#15304f","shadow":1,"shadow_blur":16}"##,
        ),
        ("RTL", true, r##"{"text":"مرحبا بالعالم 2026\nשלום עולם","size":100}"##),
        ("centre + accent", true, r##"{"text":"第一章\nThe Morning Light","size":110,"line":1,"line_color":"#ff9e33"}"##),
        (
            "box + accent left",
            false,
            r##"{"text":"Lead Name\nDirector of Photography","size":60,"align":0,"valign":2,"position":[0.08,0.86],"line":1,"line_color":"#ff9e33","line_width":8,"box":1,"box_color":"#0b0d12d0","box_radius":10}"##,
        ),
        (
            "box + accent right",
            false,
            r##"{"text":"姓名\n摄影指导","size":60,"align":2,"valign":2,"position":[0.92,0.86],"line":1,"line_color":"#33c2ff","line_width":8,"box":1,"box_color":"#ffffffe0","box_radius":0,"color":"#111111"}"##,
        ),
        (
            "balanced wrap, centre",
            true,
            r##"{"text":"光是时间的笔触，它在赛里木湖的清晨里慢慢展开，像一封写给远山的信。","size":64,"max_width":0.62,"line_spacing":1.4}"##,
        ),
        (
            "balanced wrap, Latin",
            false,
            r##"{"text":"The quick brown fox jumps over the lazy dog while the photographer waits","size":64,"max_width":0.6,"color":"#16202c","line_spacing":1.2}"##,
        ),
        (
            "paragraph, left",
            true,
            r##"{"text":"Pounce is a macOS editor and grading app. 它为中文与英文混排做了细致的处理，例如标点挤压、避头尾与“引号”。Numbers like 2026 and 4K60 sit well with 汉字。","size":44,"align":0,"position":[0.12,0.5],"max_width":0.76,"line_spacing":1.5,"weight":400}"##,
        ),
        (
            "Songti + tracking",
            false,
            r##"{"text":"山 高 水 长","font":"Songti SC","size":130,"weight":900,"tracking":120,"color":"#2a1a10"}"##,
        ),
        ("New York serif", true, r##"{"text":"The Long Road","font":"New York","size":130,"weight":500,"italic":1}"##),
        ("SF Expanded caps", true, r##"{"text":"expanded","font":"SF Pro Expanded","size":120,"weight":800,"uppercase":1,"tracking":60}"##),
        (
            "huge shadow",
            false,
            r##"{"text":"GLOW","size":240,"weight":900,"shadow":1,"shadow_offset":[0,0],"shadow_blur":160,"shadow_color":"#ff5a00ff"}"##,
        ),
        (
            "subtitle, two lines",
            true,
            r##"{"text":"我们在日出之前到达了湖边，\nand the wind was already there.","size":46,"weight":500,"valign":2,"position":[0.5,0.93],"stroke_width":2.5,"shadow":1,"shadow_blur":6}"##,
        ),
    ] {
        let ps = make(json);
        st.push((name.to_string(), half(&over(&shot(&ps, 2.0, 1920, 1080), dark), 1920, 1080, 3)));
    }
    sheet(&dir.join("styles.png"), &st, 3, 640, 360);
    // pixel level: 1080p subtitle and thin Latin, 4× nearest
    let up = |px: &[u8], w: u32, h: u32, k: u32| -> Vec<u8> {
        (0..h * k)
            .flat_map(|y| (0..w * k).flat_map(move |x| px[(((y / k) * w + x / k) * 4) as usize..][..4].to_vec()).collect::<Vec<_>>())
            .collect()
    };
    let mut px = vec![];
    for (name, dark, json) in [
        (
            "subtitle 46pt @1080p",
            true,
            r##"{"text":"湖边的风 wind","size":46,"weight":500,"stroke_width":2.5,"shadow":1,"shadow_blur":6}"##,
        ),
        ("subtitle on bright", false, r##"{"text":"湖边的风 wind","size":46,"weight":500,"stroke_width":2.5,"shadow":1,"shadow_blur":6}"##),
        ("light 26pt", true, r##"{"text":"Director of Photography 摄影","size":26,"weight":300}"##),
        ("dark on bright 26pt", false, r##"{"text":"Director of Photography 摄影","size":26,"weight":400,"color":"#101418"}"##),
    ] {
        let img = over(&shot(&make(json), 2.0, 1920, 1080), dark);
        px.push((name.to_string(), up(&crop(&img, 1920, 1080, 960.0, 540.0, 200, 60), 200, 60, 4)));
    }
    sheet(&dir.join("pixels.png"), &px, 2, 800, 240);
    // 1:1 UHD crops in mid-animation
    let mut mid = vec![];
    for (name, anim, t) in [
        ("blur", 7, 0.30),
        ("blur late", 7, 0.55),
        ("word_rise", 11, 0.30),
        ("track_in", 9, 0.40),
        ("scale", 6, 0.30),
        ("drop", 3, 0.28),
        ("wipe", 10, 0.45),
        ("slide_left", 4, 0.12),
    ] {
        let p = make(&format!(r##"{{"text":"Sayram 赛里木湖","size":84,"weight":600,"shadow":1,"anim_in":{anim},"anim_in_dur":1.0}}"##));
        let img = over(&shot(&p, t, 3840, 2160), name.len() % 2 == 0);
        mid.push((format!("{name} {:.0}% — 1:1 UHD", t * 100.0), crop(&img, 3840, 2160, 1920.0, 1080.0, 1100, 300)));
    }
    sheet(&dir.join("animation_zoom.png"), &mid, 2, 1100, 300);
    // every animation, in and out
    let mut all = vec![];
    for (i, name) in
        ["none", "fade", "rise", "drop", "slide_left", "slide_right", "scale", "blur", "typewriter", "track_in", "wipe", "word_rise"]
            .iter()
            .enumerate()
            .skip(1)
    {
        let mut p = make(
            r##"{"text":"Sayram Lake 2026\n赛里木湖的清晨","size":104,"weight":650,"shadow":1,"anim_in_dur":1.0,"anim_out_dur":1.0}"##,
        );
        p.set_f(schemas::title(), "anim_in", i as f32).unwrap();
        p.set_f(schemas::title(), "anim_out", i as f32).unwrap();
        for t in [0.08, 0.2, 0.35, 0.5, 0.75, 3.25, 3.5, 3.75] {
            let img = over(&shot(&p, t, 1920, 1080), true);
            all.push((
                format!("{name} {}", if t < 2.0 { format!("in {:.0}%", t * 100.0) } else { format!("out {:.0}%", (t - 3.0) * 100.0) }),
                half(&crop(&img, 1920, 1080, 960.0, 540.0, 1200, 420), 1200, 420, 4),
            ));
        }
    }
    sheet(&dir.join("animations.png"), &all, 8, 300, 105);
}
