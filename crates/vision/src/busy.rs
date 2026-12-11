//! Where something happens in a recording of a screen: what is typed, pointed at and opened. A picture can come closer to it.
use crate::frames::{Ctl, Order, Want, read};
use crate::image::Gray;
use pn_base::*;
use pn_media::VideoSource;
use std::sync::Arc;

/// What is different from the picture before: how much of it, and where, shares of the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Change {
    pub frame: i64,
    pub part: f32,
    pub at: [f32; 2],
    pub size: [f32; 2],
}
/// Longest side of what is looked at.
const SIDE: u32 = 160;
/// Less than this much of white is noise of the recording.
const LEAST: i32 = 65535 * 12 / 255;
/// What changes in more of the pictures than this is a clock or a film that plays, not what somebody does.
const ALWAYS: f32 = 0.35;

/// Pictures of a recording against the ones before them.
#[derive(Default)]
struct Watch {
    last: Option<Gray>,
    /// Frame, and the pixels that changed.
    seen: Vec<(i64, Vec<u32>)>,
    size: (usize, usize),
}
impl Watch {
    fn look(&mut self, frame: i64, g: &Gray) {
        let l = self.last.replace(g.clone()).filter(|l| (l.w, l.h) == (g.w, g.h));
        self.size = (g.w, g.h);
        let v = l.map_or(vec![], |l| (0..g.px.len()).filter(|i| (g.px[*i] as i32 - l.px[*i] as i32).abs() > LEAST).map(|i| i as u32).collect());
        self.seen.push((frame, v))
    }
    fn changes(self) -> Vec<Change> {
        let ((w, h), n) = (self.size, self.seen.len());
        let mut often = vec![0u32; w * h];
        self.seen.iter().flat_map(|x| &x.1).for_each(|i| often[*i as usize] += 1);
        let always = if n >= 60 { (ALWAYS * n as f32) as u32 } else { u32::MAX };
        (self.seen.into_iter())
            .map(|(frame, v)| {
                let v: Vec<usize> = v.into_iter().map(|i| i as usize).filter(|i| often[*i] <= always).collect();
                if v.is_empty() {
                    return Change { frame, ..Default::default() };
                }
                // (a pixel somewhere else does not count)
                let span = |mut x: Vec<usize>, n: usize| {
                    x.sort_unstable();
                    let cut = x.len() / 20;
                    let (a, b) = (x[cut] as f32 / n as f32, (x[x.len() - 1 - cut] + 1) as f32 / n as f32);
                    ((a + b) / 2.0, b - a)
                };
                let (x, y) = (span(v.iter().map(|i| i % w).collect(), w), span(v.iter().map(|i| i / w).collect(), h));
                Change { frame, part: v.len() as f32 / (w * h) as f32, at: [x.0, y.0], size: [x.1, y.1] }
            })
            .collect()
    }
}
/// What changes from one `step`-th frame of `from..=to` to the next.
pub fn changes(src: &Arc<dyn VideoSource>, from: i64, to: i64, step: u32, ctl: &Ctl) -> Result<Vec<Change>> {
    let mut w = Watch::default();
    read(src, Order::new(from, to).every(step), &Want::luma(SIDE, 1), ctl, |f| {
        w.look(f.index, &f.luma.context("no picture")?.levels[0]);
        Ok(true)
    })?;
    Ok(w.changes())
}
/// For a while something happens in one place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    /// Seconds.
    pub from: f64,
    pub to: f64,
    pub at: [f32; 2],
    pub size: [f32; 2],
}
/// As large as a place may be: what is larger is a page that comes or is scrolled.
const PLACE: [f32; 2] = [0.45, 0.55];
/// How far from its middle it is still the same place.
const NEAR: f32 = 0.18;
/// Seconds in which nothing happens and one waits.
const WAIT: f64 = 2.5;
/// A place of less seconds, or with fewer changes, is passed by.
const SHORT: f64 = 0.6;
const FEW: usize = 3;

#[derive(Clone, Copy)]
struct Open {
    spot: Spot,
    lo: [f32; 2],
    hi: [f32; 2],
    n: usize,
    /// Changes of all of the picture since.
    wide: usize,
}
impl Open {
    fn new(t: f64, c: &Change) -> Open {
        let e = |k: usize, s: f32| c.at[k] + s * c.size[k] / 2.0;
        Open { spot: Spot { from: t, to: t, at: c.at, size: c.size }, lo: [e(0, -1.0), e(1, -1.0)], hi: [e(0, 1.0), e(1, 1.0)], n: 1, wide: 0 }
    }
    fn near(&self, c: &Change) -> bool {
        // (pictures are wider than high)
        (self.spot.at[0] - c.at[0]).hypot((self.spot.at[1] - c.at[1]) * 0.6) < NEAR
    }
    fn add(&mut self, t: f64, c: &Change) {
        self.n += 1;
        self.wide = 0;
        self.spot.to = t;
        let k = 1.0 / self.n.min(12) as f32;
        for i in 0..2 {
            self.spot.at[i] += (c.at[i] - self.spot.at[i]) * k;
            self.lo[i] = self.lo[i].min(c.at[i] - c.size[i] / 2.0);
            self.hi[i] = self.hi[i].max(c.at[i] + c.size[i] / 2.0)
        }
    }
    fn done(self) -> Option<Spot> {
        let size = [self.hi[0] - self.lo[0], self.hi[1] - self.lo[1]];
        // all of it, where that is a place
        let at = std::array::from_fn(|i| if size[i] <= PLACE[i] { (self.lo[i] + self.hi[i]) / 2.0 } else { self.spot.at[i] });
        (self.n >= FEW && self.spot.to - self.spot.from >= SHORT).then_some(Spot { at, size, ..self.spot })
    }
}
/// The places, one after the other. Changes come with their seconds, in order.
pub fn spots(list: &[(f64, Change)]) -> Vec<Spot> {
    let (mut out, mut open, mut far): (Vec<Spot>, Option<Open>, Option<Open>) = (vec![], None, None);
    for (t, c) in list {
        if open.is_some_and(|o| t - o.spot.to > WAIT) {
            out.extend(open.take().and_then(Open::done));
            far = None
        }
        if c.part <= 0.0 {
            continue;
        }
        if c.size[0] > PLACE[0] || c.size[1] > PLACE[1] {
            // a page that comes: once is a picture that opens, twice is another page
            if let Some(o) = &mut open {
                o.wide += 1;
                if o.wide >= 3 {
                    out.extend(open.take().and_then(Open::done));
                    far = None
                }
            }
            continue;
        }
        match &mut open {
            Some(o) if o.near(c) => {
                o.add(*t, c);
                far = None
            }
            // somewhere else: once is a pointer that goes by
            Some(_) => match &mut far {
                Some(f) if f.near(c) => {
                    f.add(*t, c);
                    if f.n >= FEW {
                        out.extend(open.take().and_then(Open::done));
                        open = far.take()
                    }
                }
                _ => far = Some(Open::new(*t, c)),
            },
            None => open = Some(Open::new(*t, c)),
        }
    }
    out.extend(open.and_then(Open::done));
    out
}
/// Where the picture is looked at, and how close: a keyframe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub t: f64,
    pub zoom: f64,
    /// The middle of what is seen, shares of the picture.
    pub at: [f64; 2],
}
/// Seconds: coming closer, going away, how long one stays when nothing happens any more, and until when one goes on to the next place.
const IN: f64 = 0.7;
const OUT: f64 = 0.9;
const STAY: f64 = 1.2;
const NEXT: f64 = 2.5;

/// The way of a picture over the places in it, from a second to another, at most so much closer.
pub fn course(spots: &[Spot], from: f64, to: f64, amount: f64) -> Vec<Look> {
    const WHOLE: [f64; 2] = [0.5; 2];
    let mut out = vec![Look { t: from, zoom: 1.0, at: WHOLE }];
    let mut stay = f64::MIN;
    for s in spots.iter().filter(|s| s.to > from && s.from < to - IN) {
        let zoom = (0.62 / s.size[0].max(s.size[1]).max(0.01) as f64).clamp(1.25f64.min(amount), amount);
        // nothing but the picture is seen
        let room = 0.5 - 0.5 / zoom;
        let at = std::array::from_fn(|i| (s.at[i] as f64).clamp(0.5 - room, 0.5 + room));
        let last = out[out.len() - 1];
        let begin = (s.from - 0.5).max(last.t + 0.04).min(to - IN);
        if last.zoom > 1.0 && stay + NEXT < s.from {
            // away from the one before
            let t = stay.max(last.t + 0.04);
            out.push(Look { t, ..last });
            out.push(Look { t: t + OUT, zoom: 1.0, at: WHOLE });
        }
        let last = out[out.len() - 1];
        let begin = begin.max(last.t + 0.04);
        if begin + IN > to {
            break;
        }
        out.push(Look { t: begin, ..last });
        out.push(Look { t: begin + IN, zoom, at });
        stay = s.to + STAY
    }
    let last = out[out.len() - 1];
    if last.zoom > 1.0 && stay.max(last.t) + OUT <= to {
        let t = stay.max(last.t + 0.04);
        out.push(Look { t, ..last });
        out.push(Look { t: (t + OUT).min(to), zoom: 1.0, at: WHOLE })
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A page of 160 × 90 on which things are drawn.
    struct Page(Vec<u16>);
    impl Page {
        fn new() -> Page {
            Page(vec![60000; 160 * 90])
        }
        fn put(&mut self, x: usize, y: usize, w: usize, h: usize, v: u16) {
            for j in y..(y + h).min(90) {
                self.0[j * 160 + x..j * 160 + (x + w).min(160)].fill(v)
            }
        }
        fn gray(&self) -> Gray {
            Gray::new(160, 90, self.0.clone())
        }
    }
    fn seen(n: usize, mut draw: impl FnMut(usize, &mut Page)) -> Vec<(f64, Change)> {
        let (mut p, mut w) = (Page::new(), Watch::default());
        for i in 0..n {
            draw(i, &mut p);
            w.look(i as i64, &p.gray())
        }
        w.changes().into_iter().map(|c| (c.frame as f64 / 6.0, c)).collect()
    }
    #[test]
    fn what_is_typed_is_a_place() {
        // ten seconds: from the second on a line is typed at the upper left, from the seventh one at the lower right
        let v = seen(72, |i, p| {
            if (12..30).contains(&i) {
                p.put(20 + i - 12, 20, 1, 2, 0)
            }
            if (45..60).contains(&i) {
                p.put(110 + i - 45, 70, 1, 2, 0)
            }
        });
        let s = spots(&v);
        println!("{s:?}");
        assert_eq!(s.len(), 2, "{s:?}");
        assert!((s[0].from - 2.0).abs() < 0.2 && (s[0].to - 4.8).abs() < 0.3 && (s[0].at[0] - 0.18).abs() < 0.05 && (s[0].at[1] - 0.23).abs() < 0.04, "{s:?}");
        assert!((s[1].at[0] - 0.73).abs() < 0.05 && (s[1].at[1] - 0.79).abs() < 0.04, "{s:?}");
        let c = course(&s, 0.0, 12.0, 1.8);
        println!("{c:?}");
        assert!(c[0] == Look { t: 0.0, zoom: 1.0, at: [0.5; 2] } && c.windows(2).all(|w| w[1].t > w[0].t) && c[c.len() - 1].t <= 12.0);
        // it comes closer before, looks at it, goes from there to the next one, and away in the end
        let at = |t: f64| c.iter().rev().find(|k| k.t <= t).unwrap();
        assert!(at(1.4).zoom == 1.0 && at(2.6).zoom == 1.8 && at(5.0).zoom == 1.8 && at(8.5).zoom == 1.8 && at(11.95).zoom == 1.0, "{c:?}");
        assert!(c.iter().all(|k| k.at.iter().all(|x| (x - 0.5).abs() <= 0.5 - 0.5 / k.zoom + 1e-9)), "{c:?}");
    }
    #[test]
    fn what_goes_by_is_none() {
        // a pointer crosses the page, a page comes, a clock ticks for a minute
        assert!(spots(&seen(30, |i, p| { p.put(0, 0, 160, 90, 60000); p.put((i * 12) % 150, 40, 2, 3, 0) })).is_empty());
        assert!(spots(&seen(30, |i, p| if i % 6 == 0 { p.put(0, 0, 160, 90, (i * 1500) as u16) })).is_empty());
        assert!(spots(&seen(360, |i, p| p.put(150, 1, 4, 2, if i % 2 == 0 { 0 } else { 60000 }))).is_empty());
        assert!(spots(&[]).is_empty() && spots(&seen(40, |_, _| {})).is_empty());
        assert_eq!(course(&[], 0.0, 5.0, 2.0).len(), 1);
    }
    #[test]
    fn places_that_are_large_come_less_close() {
        let s = |w: f32| Spot { from: 2.0, to: 5.0, at: [0.1, 0.1], size: [w, 0.1] };
        let most = |w: f32, a: f64| course(&[s(w)], 0.0, 20.0, a).iter().map(|k| k.zoom).fold(0.0, f64::max);
        assert!(most(0.1, 2.0) == 2.0 && (most(0.4, 2.0) - 1.55).abs() < 1e-6 && most(0.6, 2.0) == 1.25 && most(0.1, 1.2) == 1.2);
        // at the end of the film nothing begins that has no time
        let c = course(&[Spot { from: 19.8, to: 20.0, at: [0.1; 2], size: [0.1; 2] }], 0.0, 20.0, 2.0);
        assert_eq!(c.len(), 1, "{c:?}");
    }
}
