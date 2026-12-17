//! Masks of photographs: there is one picture of each, so that more can be looked at than in a frame of film.
use super::Mask;
use crate::apple::{self, Instances};
use crate::frames::Picture;
use crate::geom::Box2;
use crate::sky::scene::WORDS;
use pn_base::*;
use rayon::prelude::*;

/// A part of a picture as a mask of the whole of it.
pub(super) fn into(p: &Picture, at: &Box2, part: &Picture, m: &Mask) -> Mask {
    let mut out = Mask::empty(p.w, p.h);
    let (x0, y0) = ((at.x * p.w as f32).floor() as i64, (at.y * p.h as f32).floor() as i64);
    for y in 0..part.h as i64 {
        for x in 0..part.w as i64 {
            let (u, v) = (x0 + x, y0 + y);
            if u >= 0 && v >= 0 && u < p.w as i64 && v < p.h as i64 {
                out.v[(v * p.w as i64 + u) as usize] = m.v[(y * part.w as i64 + x) as usize]
            }
        }
    }
    out
}
/// Everybody in a photo, one by one.
pub(super) fn each(p: &Picture) -> Result<Vec<Mask>> {
    Ok(super::figure::each(p)?.into_iter().map(|x| x.1).collect())
}
/// Everybody together.
pub(super) fn everybody(p: &Picture) -> Result<Vec<Mask>> {
    let mut all: Option<Mask> = None;
    for m in each(p)? {
        match &mut all {
            Some(a) => a.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = (*a).max(*b)),
            None => all = Some(m),
        }
    }
    Ok(all.into_iter().collect())
}
/// The sky, without those who stand in front of it. `raw`: of camera RAW, which is dark as long as it is not developed.
pub fn sky(p: &Picture, raw: bool) -> Result<Mask> {
    let light = if raw { crate::sky::photo::lit(p) } else { None };
    let p = light.as_ref().unwrap_or(p);
    let mut m = sky_of(p, false)?.0;
    flying(p, &mut m)?;
    if m.area() > 0.0 {
        without(&mut m, &people(p)?)
    }
    Ok(m)
}
/// Those whom the system sees one by one.
fn people(p: &Picture) -> Result<Vec<Mask>> {
    Ok(apple::instance_masks(p, Instances::Person)?.iter().map(|o| Mask::of(o, p.w, p.h)).collect())
}
/// Takes them out of a sky.
fn without<'a>(m: &mut Mask, them: impl IntoIterator<Item = &'a Mask>) {
    for o in them {
        m.v.iter_mut().zip(&o.v).for_each(|(a, b)| *a = a.saturating_sub(*b))
    }
}
/// The sky of a photo as light as a camera makes it, with those who stand in front of it, and whether it was found only without the grain of the picture.
fn sky_of(p: &Picture, grain: bool) -> Result<(Mask, bool)> {
    let small = less(p);
    let failed = std::cell::RefCell::new(None);
    let ask = |a: [f32; 4]| {
        let part = small.crop(&Box2::new(a[0], a[1], a[2] - a[0], a[3] - a[1]));
        let said = apple::labels(&part, 0.0).unwrap_or_else(|e| { failed.borrow_mut().get_or_insert(e); vec![] });
        WORDS.map(|names| said.iter().find(|x| names.contains(&x.0.as_str())).map_or(0.0, |x| x.1))
    };
    let m = crate::sky::photo::found(p, &ask, grain);
    if let Some(e) = failed.into_inner() {
        return Err(e);
    }
    Ok(m)
}
/// The sky of a frame of film, which may have black bars.
pub fn film_sky(p: &Picture, raw: bool) -> Result<Mask> {
    Ok(film_sky_of(p, raw, false)?.0)
}
/// The same, where another frame of the recording was found to have grain (or not), and whether this one is.
pub(super) fn film_sky_of(p: &Picture, raw: bool, grain: bool) -> Result<(Mask, bool)> {
    let Some(b) = inside_bars(p) else { return of_film(p, raw, grain) };
    let part = p.crop(&b);
    let (m, grain) = of_film(&part, raw, grain)?;
    Ok((into(p, &b, &part, &m), grain))
}
/// Of a frame of film: that of the photo without those who stand in front of it, with what footage has, and without them once more where a detector of faces or bodies
/// sees them as well (footage gives them back; what sees people one by one takes a sun on the sea for somebody, which footage then gives back rightly).
fn of_film(p: &Picture, raw: bool, grain: bool) -> Result<(Mask, bool)> {
    let light = if raw { crate::sky::photo::lit(p) } else { None };
    let lit = light.as_ref().unwrap_or(p);
    let (mut photo, grain) = sky_of(lit, grain)?;
    let them = if photo.area() > 0.0 { people(lit)? } else { vec![] };
    without(&mut photo, &them);
    // (with grain all over it, what was made for footage is no help: it took the breast of a bird and the branch under it for the blue sky behind them)
    let mut m = if grain { photo } else { with_footage(p, lit, photo)? };
    flying(lit, &mut m)?;
    if m.area() > 0.0 && !them.is_empty() {
        let seen = super::segment::witnesses(lit)?;
        without(&mut m, them.iter().filter(|o| seen.iter().any(|b| super::segment::covered(o, b) > 0.3)))
    }
    Ok((m, grain))
}
/// Words of the system for what flies, and for where an aircraft stands or is shown: ground, houses, a hall, a toy.
const FLIES: [&str; 4] = ["aircraft", "airplane", "helicopter", "airshow"];
const STANDS: [&str; 12] = ["land", "road", "grass", "structure", "building", "airport", "interior_room", "toy", "people", "wheel", "water", "snow"];
/// So surely the system says that an aircraft is there, and so little of any of `STANDS` beside it (of that).
const FLYING: f32 = 0.15;
const ELSE: f32 = 0.1;
/// So light is a white sky at least (the darkest of the three), and of its places at most so many are as white as can be: a cut-out on white, a lit studio.
const PALE: u8 = 160;
const CLIPPED: f32 = 0.25;
/// Of the edge of the picture so much is sky all round what flies.
const ROUND: f32 = 0.85;
/// An aircraft in the air under a white or grey sky, of which neither the photo's decisions nor footage's have much (there is nothing in it, and the system says
/// hardly more of such a picture than that there is an aircraft): what is around it. The system is sure of an aircraft and says of no ground, house, hall or toy; and
/// what is light and has no colour goes on without a step from the upper edge around it to all sides of the picture, the lower one too, as around nothing
/// that stands. What is as white as can be over a good part is a studio's wall or a cut-out, and stays none.
fn flying(p: &Picture, m: &mut Mask) -> Result<()> {
    let (w, h) = (p.w as usize, p.h as usize);
    let n = w * h;
    let c = |i: usize| [p.bgra[i * 4], p.bgra[i * 4 + 1], p.bgra[i * 4 + 2]];
    let light: Vec<bool> = (0..n).map(|i| { let c = c(i); c[0].min(c[1]).min(c[2]) >= PALE && colour(p, i) < COLOUR }).collect();
    if light.iter().filter(|v| **v).count() * 2 < n || (0..n).filter(|i| light[*i] && m.v[*i] > 127).count() * 2 > light.iter().filter(|v| **v).count() {
        return Ok(());
    }
    let said = apple::labels(p, 0.0)?;
    let of = |names: &[&str]| said.iter().filter(|x| names.contains(&x.0.as_str())).map(|x| x.1).fold(0.0, f32::max);
    if of(&FLIES) < FLYING || of(&STANDS) > ELSE * of(&FLIES) {
        return Ok(());
    }
    let from: Vec<bool> = (0..n).map(|i| i < w && light[i]).collect();
    let field = crate::sky::joins::goes_over(p, &from, &light);
    let edge: Vec<usize> = (0..n).filter(|i| { let (x, y) = (i % w, i / w); x == 0 || y == 0 || x + 1 == w || y + 1 == h }).collect();
    let (all, white) = (0..n).filter(|i| field[*i]).fold((0usize, 0usize), |(a, b), i| (a + 1, b + c(i).iter().all(|v| *v >= 252) as usize));
    let round = |of: &dyn Fn(usize) -> bool| { let v: Vec<usize> = edge.iter().copied().filter(|i| of(*i)).collect(); v.iter().filter(|i| field[**i]).count() as f32 >= ROUND * v.len() as f32 };
    if all * 2 < n || white as f32 > CLIPPED * all as f32 || !round(&|_| true) || !round(&|i| i >= n - w) {
        return Ok(());
    }
    (0..n).filter(|i| field[*i]).for_each(|i| m.v[i] = 255);
    Ok(())
}
/// How much of a piece of the sky as footage has it has to be that of the photo, and how little of what the photo has may be it.
const SHARED: f32 = 0.5;
const NONE_OF_IT: f32 = 0.1;
/// Where the two do not agree, a part at least so large (of the picture) is looked at by itself, so many at most.
const ASKED: f32 = 0.004;
const ASKS: usize = 8;
/// What the system says of such a part: it is sky if it says so this surely; it is not if it says less than this.
const SURE: f32 = 0.5;
const HARDLY: f32 = 0.05;
/// Words of the system for a sky by day, and for what looks like one.
const DAY: [&str; 5] = ["blue_sky", "cloudy", "sunset_sunrise", "sun", "rainbow"];
const LIKE: [&str; 6] = ["water", "water_body", "liquid", "snow", "frozen", "ocean"];
/// The sky of a photo, with what was made for footage (`sky::mask`): each is right where the other is wrong. That of footage keeps clouds that are darker than the sky and
/// the light below them down to the land, finds no sky in the sand below a ridge, nor in snow on mountains or a wall around a window at the size of films; but it takes
/// faces, rooms and hillsides for sky, and misses a deep blue one. Where both have sky it is; a piece of its sky of which the photo has half is taken whole, and a piece of
/// that of the photo that does not reach the upper edge and of which it has nearly nothing is none. A part that only one of them has and that lies beside the sky that
/// both have is held against it (`sky::joins`): where the sky goes on into it, it is sky; where it meets it with a step (a blue dome, a shirt, rock, snow on a mountain,
/// the sea) the photo's is none, unless the system is sure of it by itself. Other larger parts that only one of them has are shown to the system by themselves (what
/// lies wholly in them, of the picture as light as the photo is looked at, `lit`): what it says is sky is, what it hardly says is is not, unless it reaches the
/// upper edge and is the sky as it stands, seen past what stands between them (`sky::joins::alike`: of a white sky the system says nothing). Then snow that
/// both take for sky is taken out (`snow`), and a white sky in a frame that the system does not say was taken outside is none (`white_room`), as is one that
/// goes down to the lower edge in a frame that it takes for snow (`snowfield`). A cloud wholly in a blue sky that neither has is put back (`clouds`).
fn with_footage(p: &Picture, lit: &Picture, photo: Mask) -> Result<Mask> {
    use crate::sky::photo::pieces;
    if photo.area() <= 0.0 {
        return Ok(photo);
    }
    let film = crate::sky::mask(p);
    let (w, h) = (p.w as usize, p.h as usize);
    let mut out = photo.clone();
    for v in pieces(w, h, |i| film.v[i] > 127) {
        if v.iter().filter(|i| photo.v[**i] > 127).count() as f32 >= SHARED * v.len() as f32 {
            v.iter().for_each(|i| out.v[*i] = out.v[*i].max(film.v[*i]))
        }
    }
    for v in pieces(w, h, |i| photo.v[i] > 127) {
        let said = v.iter().map(|i| film.v[*i] as f32).sum::<f32>() / 255.0 / v.len() as f32;
        if said < NONE_OF_IT && v.iter().all(|i| *i >= w) {
            v.iter().for_each(|i| out.v[*i] = film.v[*i])
        }
    }
    // (what only one of them has, as it is now: beside the sky that both have, the sky goes on into it or something else begins there)
    let n = w * h;
    let both: Vec<bool> = (0..n).map(|i| out.v[i] > 127 && film.v[i] > 127).collect();
    use crate::sky::joins::parts;
    let mut apart: Vec<(bool, Vec<usize>)> = parts(w, h, |i| out.v[i] > 127 && film.v[i] <= 127).into_iter().map(|v| (true, v)).collect();
    apart.extend(parts(w, h, |i| film.v[i] > 127 && out.v[i] <= 127).into_iter().map(|v| (false, v)));
    apart.sort_by_key(|v| std::cmp::Reverse(v.1.len()));
    let meets = crate::sky::joins::meets(lit, &both, &apart.iter().map(|v| v.1.as_slice()).collect::<Vec<_>>());
    // (how light the sky is that both have, and a part)
    let light = |v: &[usize]| v.iter().map(|i| { let q = &lit.bgra[i * 4..i * 4 + 3]; 0.0722 * q[0] as f32 + 0.7152 * q[1] as f32 + 0.2126 * q[2] as f32 }).sum::<f32>() / v.len().max(1) as f32;
    let shared: Vec<usize> = (0..n).filter(|i| both[*i]).collect();
    let by_day = if shared.len() * 100 < n { 0.0 } else { light(&shared) };
    let mut asks = 0;
    // (parts of the photo's sky of which the system, shown them alone, said nothing)
    let mut silent: Vec<&[usize]> = vec![];
    for ((photo_has, v), meets) in apart.iter().zip(meets) {
        use crate::sky::joins::Meets;
        // (footage's, where the sky goes on into it, is sky; the photo's, where something else begins, is none unless the system is sure of it by itself)
        if !photo_has && meets == Meets::Goes {
            v.iter().for_each(|i| out.v[*i] = film.v[*i]);
            continue;
        }
        let step = *photo_has && meets == Meets::Step;
        let Some(b) = (v.len() as f32 >= ASKED * n as f32 && asks < ASKS).then(|| inner(v, w, h)).flatten() else {
            if step {
                v.iter().for_each(|i| out.v[*i] = film.v[*i])
            }
            continue;
        };
        asks += 1;
        let said = apple::labels(&lit.crop(&b), 0.0)?;
        let of = |names: &[&str]| said.iter().filter(|x| names.contains(&x.0.as_str())).map(|x| x.1).fold(0.0, f32::max);
        let (day, night, any, like) = (of(&DAY), of(&["night_sky"]), of(&["sky"]), of(&LIKE));
        // (something dark beside a sky by day that is twice as light is said to be a night sky, with the same words)
        let dark = night > day && by_day > 2.0 * light(v);
        let sky = if dark { day } else { day.max(night).max(any) };
        let sure = sky >= SURE && sky > like;
        if *photo_has && (dark || sky < HARDLY || step && !sure) || !photo_has && sure {
            v.iter().for_each(|i| out.v[*i] = film.v[*i]);
            if *photo_has && !dark && !step && sky < HARDLY {
                silent.push(v)
            }
        }
    }
    // (of a white or grey part, an overcast sky between firs, the system says nothing: one that reaches the upper edge, has the colour of the sky as it stands
    // now and is as smooth is that sky, seen past what stands between them; snow below a grey sky is as light, but lies below it)
    if !silent.is_empty() {
        let sky: Vec<usize> = (0..n).filter(|i| out.v[*i] > 127).collect();
        for v in silent {
            if v.iter().any(|i| *i < w) && crate::sky::joins::alike(lit, &sky, v) {
                v.iter().for_each(|i| out.v[*i] = photo.v[*i])
            }
        }
    }
    // (a cloud that neither has, wholly in the sky; snow that both take for sky; a white sky where the system says nothing of being outside, or that goes
    // down to the lower edge where it says snow)
    clouds(lit, &mut out)?;
    snow(lit, &mut out)?;
    if white_room(lit, &out)? || snowfield(lit, &out)? {
        return Ok(Mask::empty(p.w, p.h));
    }
    Ok(out)
}
/// Words of the system for what may stand in a sky and is no sky: aircraft, birds, people, what is built or made.
const THINGS: [&str; 10] = ["aircraft", "airplane", "bird", "animal", "people", "adult", "vehicle", "machine", "structure", "building"];
/// Puts back into a sky that has a colour (a blue one) the clouds that neither the photo nor footage found: what lies wholly in the sky (nowhere at the edge of
/// the picture, the sky all round it), is mostly whiter than the sky and nearly as light or lighter, and, shown to the system with the sky around it (a quarter
/// of its size on every side), is said to be sky surely and more surely than any thing (an airplane, a bird, somebody): its white and light places are sky.
/// Somebody before it, who has the colours of neither, stays before it. (A large white cloud with a sharp edge is no sky to either: footage's decisions take
/// it for something before the sky, the photo's for a white wall; of the part, the system says blue sky 0.705, of anything else 0.21 at most.)
fn clouds(p: &Picture, out: &mut Mask) -> Result<()> {
    let (w, h) = (p.w as usize, p.h as usize);
    let n = w * h;
    let Some(of_sky) = colour_of(p, out).filter(|c| *c >= COLOUR) else { return Ok(()) };
    let light = |i: usize| p.bgra[i * 4..i * 4 + 3].iter().copied().max().unwrap_or(0);
    let sky: Vec<bool> = (0..n).map(|i| out.v[i] > 127).collect();
    let mut lights: Vec<u8> = (0..n).filter(|i| sky[*i]).map(light).collect();
    let k = lights.len() / 2;
    let of_light = *lights.select_nth_unstable(k).1;
    let mut all: Vec<Vec<usize>> = crate::sky::photo::pieces(w, h, |i| !sky[i])
        .into_iter()
        .filter(|v| v.len() as f32 >= ASKED * n as f32 && v.iter().all(|i| { let (x, y) = (i % w, i / w); x > 0 && y > 0 && x + 1 < w && y + 1 < h }))
        .collect();
    all.sort_by_key(|v| std::cmp::Reverse(v.len()));
    for v in all.iter().take(ASKS) {
        let white: Vec<usize> = v.iter().copied().filter(|i| colour(p, *i) + WHITER < of_sky && light(*i) as f32 >= 0.9 * of_light as f32).collect();
        if white.len() * 2 < v.len() {
            continue;
        }
        let b = v.iter().fold([w, h, 0, 0], |b, i| [b[0].min(i % w), b[1].min(i / w), b[2].max(i % w + 1), b[3].max(i / w + 1)]);
        let (mx, my) = ((b[2] - b[0]) / 4, (b[3] - b[1]) / 4);
        let a = [b[0].saturating_sub(mx), b[1].saturating_sub(my), (b[2] + mx).min(w), (b[3] + my).min(h)];
        let said = apple::labels(&p.crop(&Box2::new(a[0] as f32 / w as f32, a[1] as f32 / h as f32, (a[2] - a[0]) as f32 / w as f32, (a[3] - a[1]) as f32 / h as f32)), 0.0)?;
        let of = |names: &[&str]| said.iter().filter(|x| names.contains(&x.0.as_str())).map(|x| x.1).fold(0.0, f32::max);
        let sky_said = of(&DAY).max(of(&["sky"]));
        if sky_said >= SURE && sky_said > of(&THINGS) {
            white.iter().for_each(|i| out.v[*i] = 255)
        }
    }
    Ok(())
}
/// How much less colour (of its lightness) a white piece of a sky has than that sky (as `sky::joins` has a cloud), and how much a sky has, at least, to have
/// white pieces (a white or grey sky has none). So much of its edge, at least, lies against rock in it where a white piece may be snow.
const WHITER: f32 = 0.1;
const COLOUR: f32 = 0.2;
const HOLES: f32 = 0.1;
/// Words of the system for snow.
const SNOW: [&str; 2] = ["snow", "frozen"];
/// How much colour a place has, of its lightness.
fn colour(p: &Picture, i: usize) -> f32 {
    let q = i * 4;
    let c = [p.bgra[q + 2], p.bgra[q + 1], p.bgra[q]].map(|v| v as f32);
    let hi = c[0].max(c[1]).max(c[2]);
    (hi - c[0].min(c[1]).min(c[2])) / hi.max(1.0)
}
/// How much colour the sky has in the middle (the median of its places). None: there is hardly any sky.
fn colour_of(p: &Picture, out: &Mask) -> Option<f32> {
    let n = (p.w * p.h) as usize;
    let mut all: Vec<f32> = (0..n).filter(|i| out.v[*i] > 127).map(|i| colour(p, i)).collect();
    if all.len() * 100 < n {
        return None;
    }
    let k = all.len() / 2;
    Some(*all.select_nth_unstable_by(k, f32::total_cmp).1)
}
/// The white pieces of a sky that has a colour with rock in them: they lie against what is no sky and lies wholly in the sky. A cloud has none. What the sky
/// goes over into without a step from the upper edge of the picture down (`sky::joins::goes_over`) is sky, not white: the pale band along the horizon under a
/// deep blue sky, with the dark tops of a low ridge in it.
fn not_in_sky(p: &Picture, out: &Mask) -> Vec<Vec<usize>> {
    let (w, h) = (p.w as usize, p.h as usize);
    let Some(of_sky) = colour_of(p, out).filter(|c| *c >= COLOUR) else { return vec![] };
    let sky: Vec<bool> = (0..w * h).map(|i| out.v[i] > 127).collect();
    let mut white: Vec<bool> = (0..w * h).map(|i| sky[i] && colour(p, i) + WHITER < of_sky).collect();
    let blue: Vec<bool> = (0..w * h).map(|i| sky[i] && !white[i]).collect();
    let over = crate::sky::joins::goes_over(p, &(0..w * h).map(|i| i < w && blue[i]).collect::<Vec<_>>(), &sky);
    white.iter_mut().zip(&over).for_each(|(v, o)| *v = *v && !o);
    // (what is no sky and lies in the sky, nowhere at the edge of the picture: rock in snow)
    let mut hole = vec![false; w * h];
    for v in crate::sky::photo::pieces(w, h, |i| !sky[i]) {
        if v.iter().all(|i| { let (x, y) = (i % w, i / w); x > 0 && y > 0 && x + 1 < w && y + 1 < h }) {
            v.iter().for_each(|i| hole[*i] = true)
        }
    }
    let mut not_in = vec![];
    for v in crate::sky::photo::pieces(w, h, |i| white[i]) {
        let (mut edge, mut holes) = (0usize, 0usize);
        for i in &v {
            crate::sky::photo::beside(*i, w, h, |j| if !white[j] { edge += 1; holes += hole[j] as usize })
        }
        if edge > 0 && holes as f32 >= HOLES * edge as f32 {
            not_in.push(v)
        }
    }
    not_in
}
/// Takes out of a sky that has a colour (a blue one) its white pieces where they are snow: the photo and footage both take snow on mountains for sky, and it
/// is whiter than the sky and meets it with a step, as a cloud does. Shown the part of the picture where those are that are not wholly in the sky, the system
/// says which: where it is sure of snow, and surer than of clouds there or in the whole frame, they are none. (The part has the sky above the snow in it,
/// with whatever clouds that has: six pixels further it may say clouds as surely as snow, 0.753 and 0.736 where it said 0.699 and 0.814, and the frames of a
/// film decided otherwise one after the other; the whole frame said snow 0.93 to 0.95 and clouds 0.50 to 0.59 in each of them.)
fn snow(p: &Picture, out: &mut Mask) -> Result<()> {
    let (w, h) = (p.w as usize, p.h as usize);
    let not_in = not_in_sky(p, out);
    if (not_in.iter().map(|v| v.len()).sum::<usize>() as f32) < ASKED * (w * h) as f32 {
        return Ok(());
    }
    let b = not_in.iter().flatten().fold([w, h, 0, 0], |b, i| [b[0].min(i % w), b[1].min(i / w), b[2].max(i % w + 1), b[3].max(i / w + 1)]);
    let said = apple::labels(&p.crop(&Box2::new(b[0] as f32 / w as f32, b[1] as f32 / h as f32, (b[2] - b[0]) as f32 / w as f32, (b[3] - b[1]) as f32 / h as f32)), 0.0)?;
    let of = |said: &[(String, f32)], names: &[&str]| said.iter().filter(|x| names.contains(&x.0.as_str())).map(|x| x.1).fold(0.0, f32::max);
    let snowy = |said: &[(String, f32)]| of(said, &SNOW) >= SURE && of(said, &SNOW) > of(said, &["cloudy"]);
    if of(&said, &SNOW) >= SURE && (snowy(&said) || snowy(&apple::labels(p, 0.0)?)) {
        not_in.iter().flatten().for_each(|i| out.v[*i] = 0)
    }
    Ok(())
}
/// So light (the median of its places, of the lightest of the three) is a sky as white as a lit wall; and so little does the system say of a frame that was
/// taken in a room that it was taken outside (of a man before a white sky, a red bus under a white one it says more).
const WALL: f32 = 0.7;
const INSIDE: f32 = 0.1;
/// A sky without colour and as light as a white wall where the system says neither that the frame was taken outside nor that there is sky in it (as the sky
/// of a photo asks of a white one): a white studio, a white room. A dark grey sky is no wall.
fn white_room(p: &Picture, out: &Mask) -> Result<bool> {
    use crate::sky::photo::LEAST;
    use crate::sky::scene::{outdoor, outside};
    if colour_of(p, out).is_none_or(|c| c >= COLOUR) {
        return Ok(false);
    }
    let n = (p.w * p.h) as usize;
    let mut light: Vec<u8> = (0..n).filter(|i| out.v[*i] > 127).map(|i| p.bgra[i * 4..i * 4 + 3].iter().copied().max().unwrap_or(0)).collect();
    let k = light.len() / 2;
    if (*light.select_nth_unstable(k).1 as f32) < WALL * 255.0 {
        return Ok(false);
    }
    let said = apple::labels(p, 0.0)?;
    let all = WORDS.map(|names| said.iter().find(|x| names.contains(&x.0.as_str())).map_or(0.0, |x| x.1));
    Ok(all[0] < LEAST && outside(&all) < INSIDE && outdoor(&all) < INSIDE)
}
/// How much of the lower edge of the picture a white sky reaches, at least, where it may be a field of snow; how surely the system has to say snow then.
const BELOW: f32 = 0.3;
const SNOWY: f32 = 0.25;
/// A white or grey sky that goes down to the lower edge of the picture (three tenths of it), in a frame that the system takes for snow, and more surely than
/// for sky or clouds: a slope of snow up to the upper edge with nothing of the sky (drawn, with firs and steps in it: snow 0.452, sky and clouds 0.348; films
/// took 0.972 of it for sky). A sky lies above the land: snow below a white sky meets it at a skyline, and that sky does not reach the lower edge.
fn snowfield(p: &Picture, out: &Mask) -> Result<bool> {
    if colour_of(p, out).is_none_or(|c| c >= COLOUR) {
        return Ok(false);
    }
    let (w, h) = (p.w as usize, p.h as usize);
    if ((0..w).filter(|x| out.v[(h - 1) * w + x] > 127).count() as f32) < BELOW * w as f32 {
        return Ok(false);
    }
    let said = apple::labels(p, 0.0)?;
    let of = |names: &[&str]| said.iter().filter(|x| names.contains(&x.0.as_str())).map(|x| x.1).fold(0.0, f32::max);
    Ok(of(&SNOW) >= SNOWY && of(&SNOW) > of(&["sky", "cloudy", "blue_sky"]))
}
/// The largest upright rectangle that lies wholly in a piece (on a grid of about a hundred places across), as a share of the picture. None: too small to be looked at.
fn inner(v: &[usize], w: usize, h: usize) -> Option<Box2> {
    let gw = 96.min(w);
    let gh = (h * gw / w).max(1);
    let mut on = vec![false; w * h];
    v.iter().for_each(|i| on[*i] = true);
    let at = |x: usize, y: usize| on[((y * h + h / 2) / gh).min(h - 1) * w + ((x * w + w / 2) / gw).min(w - 1)];
    let (mut tall, mut best) = (vec![0usize; gw], (0usize, [0usize; 4]));
    for y in 0..gh {
        (0..gw).for_each(|x| tall[x] = if at(x, y) { tall[x] + 1 } else { 0 });
        for x0 in 0..gw {
            let mut least = usize::MAX;
            for x1 in x0..gw {
                least = least.min(tall[x1]);
                if least == 0 {
                    break;
                }
                if least * (x1 - x0 + 1) > best.0 {
                    best = (least * (x1 - x0 + 1), [x0, y + 1 - least, x1 + 1, y + 1])
                }
            }
        }
    }
    let b = best.1;
    // (a part of a few places says nothing)
    (b[2] - b[0] >= 3 && b[3] - b[1] >= 3).then(|| Box2::new(b[0] as f32 / gw as f32, b[1] as f32 / gh as f32, (b[2] - b[0]) as f32 / gw as f32, (b[3] - b[1]) as f32 / gh as f32))
}
/// What lies between black bars, of a picture that has some.
pub fn inside_bars(p: &Picture) -> Option<Box2> {
    let (w, h) = (p.w as usize, p.h as usize);
    let black = |x: usize, y: usize| p.bgra[(y * w + x) * 4..][..3].iter().all(|v| *v < 18);
    let row = |y: &usize| (0..w).step_by((w / 97).max(1)).all(|x| black(x, *y));
    let column = |x: &usize| (0..h).step_by((h / 61).max(1)).all(|y| black(*x, y));
    let (top, bottom) = ((0..h / 3).take_while(row).count(), (2 * h / 3..h).rev().take_while(row).count());
    let (left, right) = ((0..w / 3).take_while(column).count(), (2 * w / 3..w).rev().take_while(column).count());
    // (a night has no bars: they are on both sides, and end somewhere)
    let both = |a: usize, b: usize, n: usize| a > 2 && b > 2 && a < n / 3 && b < n / 3 && a.abs_diff(b) * 8 < n;
    let (tall, wide) = (both(top, bottom, h), both(left, right, w));
    if !tall && !wide {
        return None;
    }
    let (y0, y1) = if tall { (top + 1, h - bottom - 1) } else { (0, h) };
    let (x0, x1) = if wide { (left + 1, w - right - 1) } else { (0, w) };
    Some(Box2::new(x0 as f32 / w as f32, y0 as f32 / h as f32, (x1 - x0) as f32 / w as f32, (y1 - y0) as f32 / h as f32))
}
/// What is said of a part is said of it small.
fn less(p: &Picture) -> Picture {
    let k = (p.w.max(p.h) / 1280).max(1);
    let (w, h) = (p.w / k, p.h / k);
    Picture { w, h, bgra: (0..(w * h) as usize).flat_map(|i| { let (x, y) = (i as u32 % w * k, i as u32 / w * k); mean(p, x, y, k) }).collect() }
}
/// Parts of a landscape (kinds of `land`), without those who stand in front of it.
pub fn land(p: &Picture, raw: bool, kinds: &[usize]) -> Result<Mask> {
    use crate::land;
    let light = if raw { crate::sky::photo::lit(p) } else { None };
    let lit = light.as_ref().unwrap_or(p);
    let small = less(lit);
    let s = crate::sky::look::small(lit);
    let find = || -> Result<_> {
        let ask = |a: [f32; 4]| -> Result<land::Said> {
            let said = apple::labels(&small.crop(&Box2::new(a[0], a[1], a[2] - a[0], a[3] - a[1])), 0.0)?;
            Ok(land::WORDS.map(|names| said.iter().find(|x| names.contains(&x.0.as_str())).map_or(0.0, |x| x.1)))
        };
        let said = land::parts(s.w, s.h).into_par_iter().map(ask).collect::<Result<Vec<_>>>()?;
        Ok((land::coarse(lit, &s, &said), land::told(&s, &said, kinds)))
    };
    let (found, sky) = rayon::join(find, || sky(p, raw));
    let ((all, told), sky, n) = (found?, sky?, s.w * s.h);
    // (where the sky ends is found more exactly by itself: up to there it is whatever else it may be)
    let sky = Some(sky).filter(|m| m.area() > 0.0);
    let q: Vec<f32> = (0..n)
        .map(|i| {
            let v: f32 = kinds.iter().map(|k| all[*k][i]).sum();
            if sky.is_some() { v / (1.0 - all[land::SKY][i]).max(0.05) } else { v }
        })
        .collect();
    let mut m = land::fine(lit, &s, &q, &told);
    if m.area() > 0.0 {
        let people = apple::instance_masks(lit, Instances::Person)?.iter().map(|o| Mask::of(o, p.w, p.h)).collect::<Vec<_>>();
        for o in sky.iter().chain(&people) {
            m.v.iter_mut().zip(&o.v).for_each(|(a, b)| *a = (*a).min(255 - *b))
        }
    }
    Ok(m)
}
fn mean(p: &Picture, x: u32, y: u32, k: u32) -> [u8; 4] {
    let mut s = [0u32; 4];
    for j in 0..k {
        for i in 0..k {
            let q = ((y + j) * p.w + x + i) as usize * 4;
            (0..4).for_each(|c| s[c] += p.bgra[q + c] as u32)
        }
    }
    s.map(|v| (v / (k * k)) as u8)
}
#[cfg(test)]
mod tests {
    use super::*;
    const W: u32 = 320;
    const H: u32 = 180;
    fn drawn(f: impl Fn(f32, f32) -> [f32; 3]) -> Picture {
        let rgb: Vec<u8> = (0..W * H)
            .flat_map(|i| {
                let (x, y) = ((i % W) as f32 + 0.5, (i / W) as f32 + 0.5);
                let n = ((i.wrapping_mul(2654435761) >> 28) as f32 - 8.0) / 255.0;
                f(x, y).map(|v| ((v + n) * 255.0).round().clamp(0.0, 255.0) as u8)
            })
            .collect();
        Picture::from_rgb(W, H, &rgb)
    }
    fn places(f: impl Fn(f32, f32) -> bool) -> Vec<usize> {
        (0..(W * H) as usize).filter(|i| f((*i as u32 % W) as f32 + 0.5, (*i as u32 / W) as f32 + 0.5)).collect()
    }
    /// A white sky seen on both sides of a fir is one sky; a white wall beside a grey sky is not, nor are leaves.
    #[test]
    fn a_white_sky_past_a_fir_is_that_sky() {
        let fir = |x: f32, y: f32| (150.0..180.0).contains(&x) && y < 140.0;
        let p = drawn(|x, y| if y >= 140.0 { [0.3, 0.35, 0.25] } else if fir(x, y) { [0.1, 0.25, 0.1] } else if x > 250.0 { [0.98, 0.98, 0.98] } else { [0.88, 0.9, 0.92] });
        let (left, right, wall) = (places(|x, y| x < 150.0 && y < 140.0), places(|x, y| (180.0..250.0).contains(&x) && y < 140.0), places(|x, y| x > 250.0 && y < 140.0));
        assert!(crate::sky::joins::alike(&p, &left, &right));
        assert!(!crate::sky::joins::alike(&p, &left, &wall));
        let leaves = drawn(|x, y| if y >= 140.0 { [0.3, 0.35, 0.25] } else if (180.0..250.0).contains(&x) && ((x * 0.7).sin() * (y * 0.9).cos()).abs() > 0.4 { [0.1, 0.3, 0.1] } else { [0.88, 0.9, 0.92] });
        assert!(!crate::sky::joins::alike(&leaves, &left, &right));
    }
    /// In a blue sky, a white cloud lies wholly in it; snow on a mountain below it, with rock in it, lies against what is no sky. A white or grey sky has no
    /// white pieces.
    #[test]
    fn snow_lies_against_rock_and_a_cloud_in_the_sky() {
        let ridge = |x: f32| 90.0 - 40.0 * (1.0 - ((x - 200.0) / 120.0).abs()).max(0.0);
        let cloud = |x: f32, y: f32| ((x - 70.0) / 30.0).powi(2) + ((y - 30.0) / 12.0).powi(2) < 1.0;
        let rock = |x: f32, y: f32| ((x * 0.3).sin() + (y * 0.5).cos()) > 1.2;
        let sky_of = |x: f32, y: f32| y < ridge(x) || y < 110.0 && !rock(x, y) && x > 140.0;
        let p = drawn(|x, y| if cloud(x, y) { [0.97, 0.97, 0.98] } else if y < ridge(x) { [0.35, 0.55, 0.9] } else if y < 110.0 && x > 140.0 && !rock(x, y) { [0.95, 0.96, 0.97] } else { [0.3, 0.28, 0.25] });
        let out = Mask { w: W, h: H, v: (0..W * H).map(|i| if sky_of((i % W) as f32 + 0.5, (i / W) as f32 + 0.5) { 255 } else { 0 }).collect() };
        let not_in = not_in_sky(&p, &out);
        let at = |x: usize, y: usize| not_in.iter().any(|v| v.contains(&(y * W as usize + x)));
        assert!(at(200, 100), "the snow");
        assert!(!at(70, 30), "the cloud");
        let grey = drawn(|x, y| if y < ridge(x) { [0.8, 0.8, 0.82] } else if y < 110.0 && x > 140.0 && !rock(x, y) { [0.95, 0.96, 0.97] } else { [0.3, 0.28, 0.25] });
        assert!(not_in_sky(&grey, &out).is_empty(), "a grey sky");
    }
    /// A deep blue sky that grows pale towards the horizon has less colour there than in its middle, and dark peaks stand in that band: it is sky. The snow
    /// below it, which it meets at an edge, lies against the same rock and is none.
    #[test]
    fn the_pale_band_above_a_ridge_is_sky() {
        let peak = |x: f32, y: f32| [60.0, 130.0, 210.0, 270.0].iter().any(|c| (x - c).abs() < 9.0 - (y - 104.0).abs() * 0.7);
        let p = drawn(|x, y| {
            let k = (y / 100.0).min(1.0).powi(2);
            if peak(x, y) { [0.22, 0.24, 0.3] } else if y < 106.0 { [0.22 + 0.5 * k, 0.45 + 0.47 * k, 0.85 + 0.14 * k] } else if y < 150.0 { [0.93, 0.94, 0.97] } else { [0.3, 0.28, 0.25] }
        });
        let out = Mask { w: W, h: H, v: (0..W * H).map(|i| { let (x, y) = ((i % W) as f32 + 0.5, (i / W) as f32 + 0.5); if y < 150.0 && !peak(x, y) { 255 } else { 0 } }).collect() };
        let not_in = not_in_sky(&p, &out);
        let part = |y0: usize, y1: usize| not_in.iter().flatten().filter(|i| (y0..y1).contains(&(*i / W as usize))).count();
        assert!(part(0, 102) < 60, "{} places of the band", part(0, 102));
        assert!(part(110, 150) > 35 * W as usize, "{} places of the snow", part(110, 150));
    }
}
