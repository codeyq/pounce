//! Letters that are small in a picture: number plates across the street, writing far away. The reader of the system leaves out what is less than a thirty-second of the height of what it is given, so a
//! picture is read as a whole and, twice a second, in parts that overlap; and what was read here and there only is looked for close up in every picture, so that what hides it goes where it goes.
use super::covering::{Path, speed};
use super::*;
use pn_vision::apple::{self, TextLine};
use pn_vision::frames::{Order, Picture, Want, read};
use pn_vision::geom::Box2;

pub(super) const LANGUAGES: [&str; 2] = ["en-US", "zh-Hans"];
/// A plate of so many points and more is read in a part, wherever it is (measured: of six that were 46 wide five, of 58 all; in the whole picture one and none), whatever share of the
/// picture that is: 1.2 % of the width of 3840, 2.4 % of 1920.
const POINTS: f64 = 46.0;
/// The same as a share of the width of a picture that is so wide.
pub(super) fn narrowest(wide: f64) -> f64 {
    (POINTS / wide.clamp(POINTS, 3840.0) * 1000.0).ceil() / 1000.0
}
/// So many parts side by side and one above the other, and how large each is.
const PARTS: (usize, f32) = (5, 0.25);
/// How large a picture is read as a whole: what is larger says nothing more.
const WHOLE: u32 = 1920;
fn parts() -> Vec<Box2> {
    let (n, size) = PARTS;
    let step = (1.0 - size) / (n - 1) as f32;
    (0..n * n).map(|k| Box2::new((k % n) as f32 * step, (k / n) as f32 * step, size, size)).collect()
}
fn letters(s: &str) -> usize {
    s.chars().filter(|c| c.is_alphanumeric()).count()
}
/// Reads pictures that follow each other.
pub(super) struct Reader {
    every: usize,
    n: usize,
    /// What was read in each part, and how bright it was then: where nothing is otherwise it is read again without being looked at.
    was: Vec<(Vec<u8>, Vec<TextLine>)>,
}
impl Reader {
    /// `rate`: pictures a second that are looked at.
    pub fn new(rate: f64) -> Reader {
        Reader { every: every(rate), n: 0, was: vec![] }
    }
    /// All that is read in the next picture.
    pub fn lines(&mut self, p: &Picture) -> Result<Vec<TextLine>> {
        let mut out = if p.w.max(p.h) > WHOLE { apple::text(&p.clone().shrunk(WHOLE), &LANGUAGES, true, None)? } else { apple::text(p, &LANGUAGES, true, None)? };
        let turn = self.n % self.every == 0;
        self.n += 1;
        if turn {
            self.small(p, &mut out)?
        }
        Ok(out)
    }
    /// What is read in the parts of a picture and not in the whole of it.
    pub fn small(&mut self, p: &Picture, whole: &mut Vec<TextLine>) -> Result<()> {
        let now = pn_vision::small::light(p);
        self.was.resize(PARTS.0 * PARTS.0, Default::default());
        for (b, was) in parts().iter().zip(&mut self.was) {
            if !pn_vision::small::same(b, &was.0, &now) {
                *was = (now.clone(), part(p, b)?)
            }
            for l in &was.1 {
                let on = |o: &TextLine| o.bounds.intersect(&l.bounds).area() > 0.5 * o.bounds.area().min(l.bounds.area());
                match whole.iter_mut().find(|o| on(o)) {
                    // (of two readings the one that says more)
                    Some(o) if letters(&l.text) > letters(&o.text) => *o = l.clone(),
                    Some(_) => {}
                    None => whole.push(l.clone()),
                }
            }
        }
        Ok(())
    }
}
/// The parts are read twice a second: of so many pictures one.
pub(super) fn every(rate: f64) -> usize {
    ((rate * 0.5).round() as usize).max(1)
}
/// The lines of one part, but for what its edge cuts off: that is read in the next one.
fn part(p: &Picture, b: &Box2) -> Result<Vec<TextLine>> {
    let near = 0.01 * b.w;
    let cut = |l: &Box2| b.x > 0.0 && l.x < b.x + near || b.y > 0.0 && l.y < b.y + near || b.r() < 0.999 && l.r() > b.r() - near || b.b() < 0.999 && l.b() > b.b() - near;
    Ok(apple::text(p, &LANGUAGES, true, Some(b))?.into_iter().filter(|l| !cut(&l.bounds)).collect())
}
/// Where to look for it close up: its place, as far as it can have gone, and no less than the reader needs.
fn room(b: &Box2, v: [f32; 2], p: &Picture) -> Box2 {
    let w = (b.w * 2.5 + 4.0 * v[0].abs()).max(400.0 / p.w as f32);
    let h = (b.h * 5.0 + 4.0 * v[1].abs()).max(160.0 / p.h as f32);
    Box2::centered(b.center(), w, h).clamped()
}
/// The line near a place that is this text, or a part of it.
pub(super) fn near(p: &Picture, text: &str, b: &Box2, v: [f32; 2]) -> Result<Option<TextLine>> {
    let r = room(b, v, p);
    if r.w <= 0.0 || r.h <= 0.0 {
        return Ok(None);
    }
    let of = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_uppercase).collect::<String>();
    let mine = of(text);
    let is = |l: &TextLine| { let t = of(&l.text); pn_vision::text::likeness(text, &l.text) > 0.5 || t.len() >= 3 && (mine.contains(&t) || t.contains(&mine)) };
    let far = |l: &TextLine| { let (a, c) = (l.bounds.center(), b.center()); (a[0] - c[0]).hypot(a[1] - c[1]) };
    Ok(apple::text(p, &LANGUAGES, true, Some(&r))?.into_iter().filter(is).min_by(|a, b| far(a).total_cmp(&far(b))))
}
/// Where it is expected in a frame by what was read of it before (or behind, going back), and how fast it is.
fn expected(at: &BTreeMap<i64, Box2>, f: i64, forward: bool) -> Option<(Box2, [f32; 2])> {
    let mut l: Vec<(i64, Box2)> = if forward { at.range(..f).rev().take(5).map(|x| (*x.0, *x.1)).collect() } else { at.range(f + 1..).take(5).map(|x| (*x.0, *x.1)).collect() };
    l.sort_by_key(|x| x.0);
    let v = speed(&l, forward);
    let (g, b) = if forward { *l.last()? } else { *l.first()? };
    let n = (f - g) as f32;
    Some((Box2::new(b.x + v[0] * n, b.y + v[1] * n, b.w, b.h), [v[0] * n, v[1] * n]))
}
/// What was read in fewer than half of the pictures between its first reading and its last is looked for close up in every one of them, and for two seconds before and behind them as long as it is found.
pub(super) fn closer(s: &Shot, mut o: Path, ctl: &Ctl) -> Result<Path> {
    let (a, z) = (o.at[0].0, o.at[o.at.len() - 1].0);
    if o.at.len() > 2 && o.at.len() as i64 * 2 > z - a {
        return Ok(o);
    }
    let (first, last) = s.used();
    let far = (s.f.fps() * 2.0) as i64;
    let mut at: BTreeMap<i64, Box2> = o.at.iter().copied().collect();
    for forward in [true, false] {
        let (from, to) = if forward { (a, (z + far).min(last)) } else { (z, (a - far).max(first)) };
        let mut missed = 0;
        read(&s.f.src, Order::new(from, to), &Want::picture(3840, s.f.view()), ctl, |f| {
            if at.contains_key(&f.index) {
                missed = 0;
                return Ok(true);
            }
            let p = f.picture.context("no picture")?;
            let Some((b, v)) = expected(&at, f.index, forward) else { return Ok(true) };
            match near(&p, &o.text, &b, v)? {
                Some(l) => {
                    at.insert(f.index, l.bounds);
                    missed = 0
                }
                None => missed += 1,
            }
            // (between two readings it is there; beyond them it is gone when it is not found for a while)
            Ok(missed < 8 || (a..=z).contains(&f.index))
        })?
    }
    o.at = at.into_iter().collect();
    Ok(o)
}
