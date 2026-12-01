//! Rich text: characters with a font, weight, size or colour of their own (title-rich-text).
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

const W: u32 = 1280;
const H: u32 = 360;
fn shown(text: &str, json: &str, runs: Vec<TextRun>) -> Pic {
    let mut p = Project::default();
    let mut g: ParamSet = ParamSet::default();
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    g.set_text("text", text);
    for (k, v) in v.as_object().unwrap() {
        g.set_json(schemas::title(), k, v, None).unwrap()
    }
    let c = Clip { id: p.new_id(), kind: ClipKind::Title, dur: Time::SECOND, gen_params: g, runs, ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let s = Sequence { id: p.new_id(), width: W, height: H, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() };
    render_at(&Arc::new(p), &Arc::new(s), Time::ZERO, &RenderOpts { transparent: true, ..RenderOpts::new(W, H) }, &|_: &Need| None)
}
fn run(from: u32, to: u32) -> TextRun {
    TextRun { from, to, ..Default::default() }
}
/// Columns with ink, as spans.
fn spans(p: &Pic, on: impl Fn([f32; 4]) -> bool) -> Vec<(usize, usize)> {
    let mut v: Vec<(usize, usize)> = vec![];
    for x in 0..W as usize {
        if (0..H as usize).any(|y| on(p.at(x, y))) {
            match v.last_mut() {
                Some(l) if l.1 + 1 == x => l.1 = x,
                _ => v.push((x, x)),
            }
        }
    }
    v
}
fn ink(c: [f32; 4]) -> bool {
    c[3] > 0.2
}
fn same(a: &Pic, b: &Pic, ch: usize) -> f32 {
    (0..(W * H) as usize)
        .map(|i| (a.at(i % W as usize, i / W as usize)[ch] - b.at(i % W as usize, i / W as usize)[ch]).abs())
        .fold(0.0, f32::max)
}
const PLAIN: &str = r##"{"size": 180, "font": "Helvetica Neue", "color": "#ffffff", "position": [0.5, 0.5]}"##;

#[test]
fn runs_that_say_nothing_change_nothing() {
    let a = shown("Seven words", PLAIN, vec![]);
    for r in [vec![run(0, 5)], vec![run(50, 90)], vec![TextRun { size: Some(1.0), ..run(2, 4) }]] {
        let b = shown("Seven words", PLAIN, r.clone());
        assert!((0..4).all(|c| same(&a, &b, c) < 1.0 / 255.0), "{r:?}");
    }
    assert!(!spans(&a, ink).is_empty());
}
#[test]
fn colours_change_at_the_character_and_nothing_moves() {
    let a = shown("HIHI", PLAIN, vec![]);
    let b = shown("HIHI", PLAIN, vec![TextRun { color: Some([1.0, 0.0, 0.0, 1.0]), ..run(1, 3) }]);
    assert!(same(&a, &b, 3) < 2.0 / 255.0, "the coverage is the same: {}", same(&a, &b, 3));
    let (all, red) = (spans(&a, ink), spans(&b, |c| c[3] > 0.2 && c[1] < 0.3 * c[0]));
    assert_eq!(all.len(), 4, "four letters: {all:?}");
    assert_eq!(red.len(), 2, "{red:?}");
    assert!((red[0].0 as i64 - all[1].0 as i64).abs() <= 1 && (red[1].1 as i64 - all[2].1 as i64).abs() <= 1, "{red:?} in {all:?}");
    // colours look like the colour of a whole title
    let whole = shown("HIHI", r##"{"size": 180, "font": "Helvetica Neue", "color": "#ff0000", "position": [0.5, 0.5]}"##, vec![]);
    let x = (all[1].0 + all[1].1) / 2;
    let y = H as usize / 2;
    assert!((0..3).all(|c| (b.at(x, y)[c] - whole.at(x, y)[c]).abs() < 2.0 / 255.0), "{:?} {:?}", b.at(x, y), whole.at(x, y));
}
#[test]
fn sizes_and_weights_stand_on_one_line() {
    let a = shown("HH", PLAIN, vec![]);
    let b = shown("HH", PLAIN, vec![TextRun { size: Some(2.0), ..run(1, 2) }]);
    let bottom = |p: &Pic, s: (usize, usize)| (0..H as usize).rev().find(|y| (s.0..=s.1).any(|x| ink(p.at(x, *y)))).unwrap();
    let top = |p: &Pic, s: (usize, usize)| (0..H as usize).find(|y| (s.0..=s.1).any(|x| ink(p.at(x, *y)))).unwrap();
    let (sa, sb) = (spans(&a, ink), spans(&b, ink));
    assert_eq!((sa.len(), sb.len()), (2, 2), "{sa:?} {sb:?}");
    assert!((bottom(&b, sb[0]) as i64 - bottom(&b, sb[1]) as i64).abs() <= 1, "one base line");
    let h = |p: &Pic, s: (usize, usize)| (bottom(p, s) - top(p, s) + 1) as f64;
    assert!((h(&b, sb[1]) / h(&b, sb[0]) - 2.0).abs() < 0.05, "twice as high: {} {}", h(&b, sb[0]), h(&b, sb[1]));
    assert!((h(&b, sb[0]) - h(&a, sa[0])).abs() <= 1.0);
    let c = shown("II", PLAIN, vec![TextRun { weight: Some(900.0), ..run(1, 2) }]);
    let sc = spans(&c, ink);
    assert!(sc[1].1 - sc[1].0 > sc[0].1 - sc[0].0 + 3, "a heavy letter is wider: {sc:?}");
}
#[test]
fn chinese_and_marks_belong_to_their_characters() {
    // characters, not bytes: the second of three
    let b = shown("夜雨声", PLAIN, vec![TextRun { color: Some([0.0, 0.0, 1.0, 1.0]), ..run(1, 2) }]);
    let (all, blue) = (spans(&b, ink), spans(&b, |c| c[3] > 0.2 && c[0] < 0.3 * c[2]));
    let (l, r) = (all[0].0, all[all.len() - 1].1);
    let third = (r - l) as f64 / 3.0;
    assert!(
        !blue.is_empty() && blue[0].0 as f64 > l as f64 + 0.8 * third && (blue[blue.len() - 1].1 as f64) < l as f64 + 2.2 * third,
        "{blue:?} in {l}..{r}"
    );
    // a run over a line break
    let t = shown("AB\nCD", PLAIN, vec![TextRun { color: Some([1.0, 0.0, 0.0, 1.0]), ..run(1, 4) }]);
    let red = |x0: usize, x1: usize, y0: usize, y1: usize| {
        (y0..y1).any(|y| (x0..x1).any(|x| t.at(x, y)[3] > 0.3 && t.at(x, y)[1] < 0.3 * t.at(x, y)[0]))
    };
    let s = spans(&t, ink);
    let m = (s[0].0 + s[s.len() - 1].1) / 2;
    let h = H as usize / 2;
    assert!(
        !red(0, m - 4, 0, h - 8)
            && red(m + 4, W as usize, 0, h - 8)
            && red(0, m - 4, h + 8, H as usize)
            && !red(m + 4, W as usize, h + 8, H as usize)
    );
}
