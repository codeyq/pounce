//! Words of captions light up exactly when they are said, in every mode, Latin and Chinese, and the pictures say so.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::Image;
use pn_model::schemas;
use pn_model::*;
use pn_render::titles::{self, Encoding, Request, words};
use pn_render::*;

const W: u32 = 1920;
const H: u32 = 1080;
fn make(json: &str) -> ParamSet {
    let mut p = ParamSet::default();
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    for (k, v) in v.as_object().unwrap() {
        p.set_json(schemas::title(), k, v, None).unwrap();
    }
    p
}
fn at(ms: i64) -> Time {
    Time::from_scale(ms, 1000)
}
fn said(v: &[(&str, i64, i64)]) -> Vec<CaptionWord> {
    v.iter().map(|(t, a, b)| CaptionWord { t: at(*a), dur: at(b - a), text: t.to_string() }).collect()
}
fn picture(p: &ParamSet, w: &[CaptionWord], t: Time) -> Image {
    let enc = Encoding::new(space("rec709"), 203.0, 100.0);
    let r = Request { params: p, t, tau: t.secs(), dur: 10.0, w: W, h: H, enc };
    read_image(&gpu().main, &titles::render_words(&gpu().main, &r, w, t).unwrap(), "rec709").unwrap()
}
/// Places of the words on the screen.
fn places(p: &ParamSet, w: &[CaptionWord]) -> Vec<Rect> {
    let b = titles::measure_params(p, Time::ZERO, W, H);
    let spans = pn_model::transcript::caption_spans(p.text("text"), w);
    spans
        .iter()
        .map(|s| {
            let l = b.lines.iter().find(|l| l.start <= s.start && l.end >= s.end).unwrap();
            let x = |i: usize| l.carets.iter().find(|c| c.0 >= i).map_or(l.rect.r(), |c| c.1);
            rect(x(s.start), l.rect.y, x(s.end) - x(s.start), l.rect.h)
        })
        .collect()
}
/// Mean colour of the opaque pixels in a rect, and how many there are.
fn ink(i: &Image, r: Rect) -> ([f32; 3], usize) {
    let (mut c, mut n) = ([0.0f32; 3], 0);
    for y in r.y.max(0.0) as u32..(r.b().min(H as f32)) as u32 {
        for x in r.x.max(0.0) as u32..(r.r().min(W as f32)) as u32 {
            let p = i.px[(y * W + x) as usize];
            if p[3] > 0.98 {
                (0..3).for_each(|k| c[k] += p[k]);
                n += 1
            }
        }
    }
    (c.map(|v| v / n.max(1) as f32), n)
}
/// Yellow, as against white.
fn lit(c: [f32; 3]) -> bool {
    c[2] < 0.6 * c[0]
}
const LATIN: &[(&str, i64, i64)] = &[
    ("Before", 200, 600),
    ("sunrise,", 600, 1100),
    ("the", 1500, 1700),
    ("valley", 1700, 2300),
    ("is", 2300, 2400),
    ("silent.", 2400, 3000),
];
const HAN: &[(&str, i64, i64)] =
    &[("日出", 200, 600), ("之前，", 600, 1100), ("山谷", 1500, 1700), ("里", 1700, 1900), ("一片", 1900, 2400), ("寂静。", 2400, 3000)];

#[test]
fn the_word_that_is_said_is_lit() {
    for (text, words) in [("Before sunrise,\\nthe valley is silent.", LATIN), ("日出之前 山谷里\\n一片寂静", HAN)] {
        let w = said(words);
        for anim in ["highlight", "pop"] {
            let p = make(&format!(r##"{{"text":"{text}","size":80,"weight":700,"word_anim":"{anim}"}}"##));
            let place = places(&p, &w);
            for f in 0..80 {
                let t = at(f * 40 + 20);
                let img = picture(&p, &w, t);
                // what the times say: the word itself, or the one before when the next follows within 0.3 s
                let want = words.iter().position(|x| t >= at(x.1) && t < at(x.2)).or_else(|| {
                    words.iter().rposition(|x| t >= at(x.2)).filter(|i| words.get(i + 1).is_some_and(|n| n.1 - words[*i].2 <= 300))
                });
                assert_eq!(words::lit(&w, t), want);
                for (i, r) in place.iter().enumerate() {
                    let (c, n) = ink(&img, r.inset2(2.0, 0.0));
                    assert!(n > 20, "{text} word {i} at frame {f}");
                    assert_eq!(lit(c), want == Some(i), "{anim} {text}: word {i} at frame {f}: {c:?}");
                }
            }
        }
    }
}
/// Letters that were given a colour of their own (compositing) are lit like the others, and have their colour when they are not (story).
#[test]
fn letters_of_their_own_colour_are_lit_too() {
    let w = said(LATIN);
    // "valley" in blue
    let run = r#"[{"from": 20, "to": 26, "color": [0.0, 0.0, 1.0, 1.0]}]"#;
    let of = |anim: &str| {
        let mut p = make(&format!(r##"{{"text":"Before sunrise, the valley is silent.","size":80,"weight":700,"word_anim":"{anim}"}}"##));
        p.set_text("runs#", run);
        p
    };
    let blue = |c: [f32; 3]| c[2] > 0.5 && c[0] < 0.3;
    let p = of("highlight");
    let place = places(&p, &w);
    for (t, own, light) in [(1000, true, false), (2000, false, true), (2800, true, false)] {
        let img = picture(&p, &w, at(t));
        let (c, n) = ink(&img, place[3].inset2(3.0, 0.0));
        assert!(n > 20 && (blue(c), lit(c)) == (own, light), "{t}: {c:?}");
        let (c, _) = ink(&img, place[2].inset2(3.0, 0.0));
        assert!(!blue(c), "its neighbour at {t}: {c:?}");
    }
    // half way through the word: lit up to there, its own colour behind
    let p = of("karaoke");
    let img = picture(&p, &w, at(2000));
    let r = place[3];
    let part = |a: f32, b: f32| ink(&img, rect(r.x + r.w * a, r.y, r.w * (b - a), r.h)).0;
    assert!(lit(part(0.02, 0.3)) && blue(part(0.7, 0.98)), "{:?} {:?}", part(0.02, 0.3), part(0.7, 0.98));
}
#[test]
fn colour_runs_through_a_karaoke_line() {
    let w = said(LATIN);
    let p = make(r##"{"text":"Before sunrise, the valley is silent.","size":80,"weight":700,"word_anim":"karaoke"}"##);
    let place = places(&p, &w);
    let share = |t: Time, r: Rect| {
        let img = picture(&p, &w, t);
        let cols: Vec<bool> = (0..20)
            .map(|k| ink(&img, rect(r.x + r.w * k as f32 / 20.0, r.y, r.w / 20.0, r.h)))
            .filter(|c| c.1 > 4)
            .map(|c| lit(c.0))
            .collect();
        // lit from the left, without holes
        assert!(cols.windows(2).filter(|w| w[0] != w[1]).count() <= 1, "{cols:?}");
        cols.iter().filter(|l| **l).count() as f32 / cols.len() as f32
    };
    assert_eq!((share(at(100), place[0]), share(at(700), place[0])), (0.0, 1.0));
    for (t, want) in [(1850, 0.25), (2000, 0.5), (2150, 0.75)] {
        let s = share(at(t), place[3]);
        assert!((s - want).abs() <= 0.16, "{t}: {s}");
    }
    // between words everything that was said stays lit
    assert_eq!((share(at(1300), place[1]), share(at(1300), place[2])), (1.0, 0.0));
    assert_eq!(share(at(5000), place[5]), 1.0);
}
#[test]
fn words_appear_when_they_are_said() {
    let w = said(HAN);
    let p = make(r##"{"text":"日出之前，山谷里一片寂静。","size":80,"weight":700,"shadow":1,"stroke_width":3,"word_anim":"build"}"##);
    let place = places(&p, &w);
    for (t, n) in [(100, 0), (500, 1), (1000, 2), (1450, 2), (1690, 3), (2350, 5), (2900, 6)] {
        let img = picture(&p, &w, at(t));
        for (i, r) in place.iter().enumerate() {
            assert_eq!(ink(&img, *r).1 > 20, i < n, "{t}: word {i}");
        }
    }
    // nothing at all before the first word, not even a shadow
    assert!(picture(&p, &w, at(100)).px.iter().all(|p| p[3] < 1e-3));
}
#[test]
fn a_field_and_a_larger_word() {
    let w = said(LATIN);
    let plain = make(r##"{"text":"Before sunrise, the valley is silent.","size":80,"weight":700}"##);
    let field = make(r##"{"text":"Before sunrise, the valley is silent.","size":80,"weight":700,"word_anim":"field"}"##);
    let place = places(&field, &w);
    let img = picture(&field, &w, at(2000));
    for (i, r) in place.iter().enumerate() {
        // above the letters
        let c = img.px[((r.y - 2.0) as u32 * W + r.cx() as u32) as usize];
        assert_eq!(c[3] > 0.9, i == 3, "word {i} {c:?}");
        if i == 3 {
            assert!(c[2] < 0.6 * c[0], "{c:?}");
        }
    }
    // the letters keep their colour
    assert!((ink(&img, place[0]).0[2] - 1.0).abs() < 0.02);
    let pop = make(r##"{"text":"Before sunrise, the valley is silent.","size":80,"weight":700,"word_anim":"pop"}"##);
    let (a, b) = (
        ink(&picture(&plain, &[], at(2000)), place[3].inset2(-12.0, -12.0)).1,
        ink(&picture(&pop, &w, at(2000)), place[3].inset2(-12.0, -12.0)).1,
    );
    assert!(b as f32 > a as f32 * 1.13, "{a} {b}");
    // without words nothing of it is drawn
    assert_eq!(picture(&pop, &[], at(2000)).px, picture(&plain, &[], at(2000)).px);
}
#[test]
fn a_caption_lights_up_through_the_renderer() {
    let r = FrameRate::new(25, 1);
    let mut p = Project::default();
    let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, start: at(1000), dur: at(4000), words: said(LATIN), ..Default::default() };
    c.gen_params.set_text("text", "Before sunrise,\nthe valley is silent.");
    let mut style = make(r##"{"word_anim":"highlight","weight":700}"##);
    style.merge(&make(r##"{"size":90}"##));
    let t = Track { id: p.new_id(), kind: TrackKind::Subtitle, style, clips: vec![std::sync::Arc::new(c)], ..Default::default() };
    let id = p.add_sequence(Sequence { rate: r, width: W, height: H, subs: vec![std::sync::Arc::new(t)], ..Default::default() });
    let p = std::sync::Arc::new(p);
    let s = p.seq(id).unwrap().clone();
    let yellow = |f: i64| {
        let i = render_image(&gpu().main, &Plan::build(&p, &s, r.from_frame(f), &RenderOpts::new(W, H)), &|_: &Need| None).unwrap().0;
        i.px.iter().filter(|p| p[0] > 0.7 && p[2] < 0.4 * p[0]).count()
    };
    // "Before" is said from 0.2 s of the caption: frame 30 of the timeline; its middle counts
    assert_eq!(yellow(29), 0);
    assert!(yellow(30) > 100);
    // the pause after "sunrise," is longer than 0.3 s
    assert!(yellow(52) == 0 && yellow(51) > 100 && yellow(63) > 50);
}
