//! Makes the decisions for the sky of photographs (crates/vision/src/sky/photo.bin) of photos whose sky was marked by hand: examples/sky/photos.txt says which they are, where they are
//! from and what was marked.
//!
//! `sky_photos DIR OUT` (DIR: the photos, NAME.jpg). What the system says of a photo is asked once and kept in DIR/said: the same photos and the same answers make the same file. The
//! file that comes with the program was made so, with nothing else set. `SHOW=DIR2`: what is said of every photo by decisions that were not made of it.
use pn_base::*;
use pn_vision::apple;
use pn_vision::frames::Picture;
use pn_vision::geom::Box2;
use pn_vision::sky::look::{Around, Looks, Small, small};
use pn_vision::sky::scene::{Edges, LEAK, STEP, Said, Says, WORDS, asked, asked_again, detail};
use pn_vision::sky::{STAGES, surely};
use pn_vision::sky::trees::Forest;
use rayon::prelude::*;
#[path = "sky/grow.rs"]
mod grow;
use grow::{Dice, Rows, forest};

/// Ways of every photo beside itself (the last is by a lake, if it can be), parts that are left out in turn, rows of every photo, sets of decisions whose mean is taken.
const WAYS: usize = 5;
const FOLDS: usize = 4;
const ROWS: usize = 240;
const SETS: usize = 2;
const TREES: usize = 100;

// ------------------------------------------------------------------ what was marked
const SKY: u8 = 255;
const NONE: u8 = 0;
const UNSAID: u8 = 128;
/// What the colours beside it say where nothing was marked.
const LIKE_SKY: u8 = 250;
const LIKE_NONE: u8 = 5;
#[derive(Clone)]
struct Photo {
    name: String,
    first: u8,
    /// Outlines in shares of the photo, and what is within them.
    marks: Vec<(Vec<[f32; 2]>, u8)>,
}
fn photo(line: &str) -> Result<Photo> {
    let v: Vec<&str> = line.split('|').collect();
    ensure!(v.len() > 2, "not a photo: {line}");
    let points = |s: &str| -> Result<Vec<[f32; 2]>> {
        s.split_whitespace().map(|p| { let (x, y) = p.split_once(',').context("not a point")?; Ok([x.parse::<f32>()? / 100.0, y.parse::<f32>()? / 100.0]) }).collect()
    };
    let mut p = Photo { name: v[0].into(), first: UNSAID, marks: vec![] };
    for m in &v[2..] {
        match m.split_once(' ') {
            None => p.first = match *m { "none" => NONE, "all" => SKY, "?all" => UNSAID, _ => bail!("{}: {m}", p.name) },
            Some(("T", l)) => { let l = points(l)?; p.marks.push(([vec![[0.0, -0.05]], l, vec![[1.0, -0.05]]].concat(), SKY)) }
            Some(("N", l)) => { let l = points(l)?; p.marks.push(([vec![[0.0, 1.06]], l, vec![[1.0, 1.06]]].concat(), NONE)) }
            Some((k, l)) => p.marks.push((points(l)?, match k { "+" => SKY, "-" => NONE, "?" => UNSAID, _ => bail!("{}: {m}", p.name) })),
        }
    }
    Ok(p)
}
fn within(o: &[[f32; 2]], q: [f32; 2]) -> bool {
    let mut is = false;
    for k in 0..o.len() {
        let (a, b) = (o[k], o[(k + 1) % o.len()]);
        if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0] { is = !is }
    }
    is
}
/// What was marked at every place of the small picture of a part of a photo; where two marks meet nothing.
fn marked(p: &Photo, way: &Way, s: &Small) -> Vec<u8> {
    let at = |q: [f32; 2]| p.marks.iter().rev().find(|m| within(&m.0, q)).map_or(p.first, |m| m.1);
    (0..s.w * s.h)
        .map(|i| {
            let mut v = (0..9).map(|k| {
                let (x, y): (f32, f32) = (((i % s.w) as f32 + (k % 3) as f32 * 0.4 + 0.1) / s.w as f32, ((i / s.w) as f32 + (k / 3) as f32 * 0.4 + 0.1) / s.h as f32);
                if y > way.lake { return NONE }
                at([way.part[0] + way.part[2] * if way.flip { 1.0 - x } else { x }, way.part[1] + way.part[3] * y])
            });
            let first = v.next().unwrap_or(UNSAID);
            if v.all(|x| x == first) { first } else { UNSAID }
        })
        .collect()
}
/// Where nothing was marked between what is sky and what is none, the colours beside it say it, if they are sure.
fn between(s: &Small, m: &[u8]) -> Vec<u8> {
    const SURE: f32 = 1.5;
    let p: Vec<f32> = m.iter().map(|v| match *v { SKY => 1.0, NONE => 0.0, _ => 0.5 }).collect();
    let long = s.w.max(s.h);
    let (near, wide) = (Around::new(s, &p, (long / 14).max(2)), Around::new(s, &p, (long / 8).max(2)));
    (0..m.len())
        .map(|i| {
            if m[i] != UNSAID || !(near.both(i) || wide.both(i)) {
                return m[i];
            }
            let uv = [((i % s.w) as f32 + 0.5) / s.w as f32, ((i / s.w) as f32 + 0.5) / s.h as f32];
            let (a, b) = (near.says(s.c[i], uv), wide.says(s.c[i], uv));
            if a.min(b) > SURE { LIKE_SKY } else if a.max(b) < -SURE { LIKE_NONE } else { UNSAID }
        })
        .collect()
}
// ------------------------------------------------------------------ the photos, and other ways of them
/// A part of a photo (left, top, width, height in shares of it), the other way round or not; and where a lake begins (a share of the height of it).
struct Way {
    part: [f32; 4],
    flip: bool,
    lake: f32,
}
fn load(path: &std::path::Path) -> Result<Picture> {
    let i = pn_media::preview(path, 2048)?;
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    Ok(Picture::from_rgb(i.w, i.h, &rgb))
}
/// A part of it, darker or lighter, warmer or colder, with noise: always the same for the same name.
fn otherwise(p: &Picture, name: &str) -> (Picture, Way) {
    let mut d = Dice(hash64(name.as_bytes(), 7));
    let d = &mut d;
    let (w, h) = (p.w as f64, p.h as f64);
    let k = d.of(0.5, 1.0);
    let shape = [1.5, 1.5, 1.33, 0.667, 0.75, 1.0, 1.78, w / h][d.pick(8)];
    let (mut cw, mut ch) = (w * k, w * k / shape);
    if ch > h {
        ch = h * k;
        cw = w.min(ch * shape)
    }
    let (x0, y0) = ((d.next() * (w - cw)) as usize, (if d.is(0.5) { d.next() } else if d.is(0.5) { 0.0 } else { d.of(0.0, 0.4) } * (h - ch)) as usize);
    let (cw, ch) = ((cw as usize).clamp(32, p.w as usize - x0), (ch as usize).clamp(32, p.h as usize - y0));
    let flip = d.is(0.5);
    let change = d.is(0.75);
    let gain = 2f64.powf(d.of(-2.0, 0.9));
    let tint = [gain * d.of(0.82, 1.22), gain, gain * d.of(0.82, 1.22)];
    let (much, curve) = (d.of(0.4, 1.3), d.of(0.8, 1.25));
    let grain = if d.is(0.4) { d.of(0.0, 0.03) } else { 0.0 };
    let mut bgra = Vec::with_capacity(cw * ch * 4);
    for j in 0..ch {
        for i in 0..cw {
            let q = ((y0 + j) * p.w as usize + x0 + if flip { cw - 1 - i } else { i }) * 4;
            let mut c = [2, 1, 0].map(|k| (p.bgra[q + k] as f64 / 255.0).powf(2.2));
            if change {
                c = std::array::from_fn(|k| c[k] * tint[k]);
                let y = 0.21 * c[0] + 0.72 * c[1] + 0.07 * c[2];
                c = c.map(|v| (y + (v - y) * much).max(0.0).powf(curve))
            }
            let c = c.map(|v| v.clamp(0.0, 1.0).powf(1.0 / 2.2) + (d.next() + d.next() + d.next() - 1.5) * 2.0 * grain);
            bgra.extend([c[2], c[1], c[0], 1.0].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8))
        }
    }
    let part = [x0 as f64 / w, y0 as f64 / h, cw as f64 / w, ch as f64 / h].map(|v| v as f32);
    (Picture { w: cw as u32, h: ch as u32, bgra }, Way { part, flip, lake: 2.0 })
}
/// The same with a lake: from where nothing is sky any more everything above is seen in it once more, upside down, darker, in ripples. None: the sky does not end, or there is none.
fn by_a_lake(p: &Picture, of: &Photo, name: &str) -> Option<(Picture, Way)> {
    let whole = Way { part: [0.0, 0.0, 1.0, 1.0], flip: false, lake: 2.0 };
    let s = small(p);
    let m = marked(of, &whole, &s);
    let row = |y: usize, v: u8| m[y * s.w..(y + 1) * s.w].iter().filter(|x| **x == v).count();
    let ends = (0..s.h).find(|y| row(*y, NONE) * 20 > s.w * 19)?;
    if (0..ends).map(|y| row(y, SKY)).sum::<usize>() * 8 < s.w * s.h {
        return None;
    }
    let mut d = Dice(hash64(name.as_bytes(), 11));
    let d = &mut d;
    let (w, h) = (p.w as usize, p.h as usize);
    let shore = (((ends as f64 / s.h as f64) + d.of(0.0, 0.05)) * h as f64) as usize;
    let deep = ((shore as f64 * d.of(0.3, 0.9)) as usize).clamp(8, shore - 1);
    if shore < 64 || shore > h {
        return None;
    }
    let (dark, blue, ripple, long) = (d.of(0.55, 0.95), d.of(0.95, 1.1), d.of(0.0, 12.0), d.of(1.5, 9.0));
    let mut bgra = p.bgra[..shore * w * 4].to_vec();
    for y in 0..deep {
        // (larger towards whoever looks)
        let k = y as f64 / deep as f64;
        let wave = ((y as f64 / (long * (0.5 + 2.0 * k))).sin() + 0.6 * (y as f64 / (long * 0.37 * (0.5 + 2.0 * k))).sin()) * ripple * (0.2 + k);
        for x in 0..w {
            let shift = wave * (1.0 + 0.5 * (x as f64 / 170.0 + y as f64 / 31.0).sin());
            let (u, v) = ((x as f64 + shift * 0.4).clamp(0.0, w as f64 - 1.0) as usize, (shore as f64 - 1.0 - y as f64 + shift).clamp(0.0, shore as f64 - 1.0) as usize);
            let q = (v * w + u) * 4;
            bgra.extend([p.bgra[q] as f64 * dark * blue, p.bgra[q + 1] as f64 * dark, p.bgra[q + 2] as f64 * dark, 255.0].map(|v| v.clamp(0.0, 255.0) as u8))
        }
    }
    let all = shore + deep;
    Some((Picture { w: p.w, h: all as u32, bgra }, Way { part: [0.0, 0.0, 1.0, all as f32 / h as f32], flip: false, lake: shore as f32 / all as f32 }))
}
/// What the system says of a picture, asked once.
fn says(p: &Picture, s: &Small, keep: &std::path::Path) -> Result<Says> {
    let had: Vec<f32> = std::fs::read(keep).map(|b| b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()).unwrap_or_default();
    let mut all: Vec<Said> = had.as_chunks().0.to_vec();
    let (known, at) = (all.len(), std::cell::Cell::new(0));
    let k = (p.w.max(p.h) / 1280).max(1);
    let (w, h) = (p.w / k, p.h / k);
    let less = Picture { w, h, bgra: (0..w * h).flat_map(|i| { let q = ((i / w * k * p.w + i % w * k) * 4) as usize; [p.bgra[q], p.bgra[q + 1], p.bgra[q + 2], 255] }).collect() };
    let failed = std::cell::RefCell::new(None);
    let new = std::cell::RefCell::new(vec![]);
    let ask = |a: [f32; 4]| -> Said {
        let i = at.replace(at.get() + 1);
        if i < known {
            return all[i];
        }
        let said = apple::labels(&less.crop(&Box2::new(a[0], a[1], a[2] - a[0], a[3] - a[1])), 0.0).unwrap_or_else(|e| { failed.borrow_mut().get_or_insert(e); vec![] });
        let v = WORDS.map(|names| said.iter().find(|x| names.contains(&x.0.as_str())).map_or(0.0, |x| x.1));
        new.borrow_mut().push(v);
        v
    };
    let whole = ask([0.0, 0.0, 1.0, 1.0]);
    let out = Says::of((s.w, s.h), whole, &ask);
    if let Some(e) = failed.into_inner() {
        return Err(e);
    }
    all.extend(new.into_inner());
    if all.len() > known {
        std::fs::write(keep, all.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())?
    }
    Ok(out)
}
struct Shot {
    photo: usize,
    way: usize,
    fold: usize,
}
struct Seen {
    s: Small,
    l: Looks,
    e: Edges,
    marks: Vec<u8>,
}
fn seen(dir: &std::path::Path, p: &Photo, way: usize) -> Result<Seen> {
    let whole = load(&dir.join(format!("{}.jpg", p.name)))?;
    let name = format!("{}__{way}", p.name);
    let (pic, w) = match way {
        0 => (whole, Way { part: [0.0, 0.0, 1.0, 1.0], flip: false, lake: 2.0 }),
        WAYS => by_a_lake(&whole, p, &name).unwrap_or_else(|| otherwise(&whole, &name)),
        _ => otherwise(&whole, &name),
    };
    let s = small(&pic);
    let says = says(&pic, &s, &dir.join("said").join(format!("{name}.said")))?;
    let l = asked(&s, &detail(&pic, &s), &says, &surely(&s));
    let marks = between(&s, &marked(p, &w, &s));
    let e = Edges::new(&s, STEP, LEAK);
    Ok(Seen { s, l, e, marks })
}
/// What is said after the stages that there are.
fn said(stages: &[Forest], v: &Seen) -> Vec<f32> {
    let mut p = vec![];
    for (k, f) in stages.iter().enumerate() {
        let e = if k == 0 { f.sum(&v.l) } else { let mut all = v.l.all.clone(); all.extend(asked_again(&v.s, &v.e, &p)); f.sum(&Looks { n: v.l.n, all }) };
        p = e.iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect()
    }
    p
}
fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let (dir, out) = (std::path::Path::new(a.get(1).context("sky_photos DIR OUT")?), a.get(2).context("sky_photos DIR OUT")?);
    std::fs::create_dir_all(dir.join("said"))?;
    let photos: Vec<Photo> = include_str!("sky/photos.txt").lines().filter(|l| !l.starts_with('#')).map(photo).collect::<Result<_>>()?;
    let shots: Vec<Shot> = (0..photos.len() * (WAYS + 1)).map(|k| { let photo = k / (WAYS + 1); Shot { photo, way: k % (WAYS + 1), fold: (hash64(photos[photo].name.as_bytes(), 3) % FOLDS as u64) as usize } }).collect();
    println!("{} photos, {} pictures", photos.len(), shots.len());
    // of each fold those that were made of the others, and those of all
    let mut made: Vec<Vec<Forest>> = vec![vec![]; FOLDS + 1];
    for (set, stage) in (0..SETS).flat_map(|s| (0..STAGES).map(move |k| (s, k))) {
        let t0 = std::time::Instant::now();
        // columns, what each row is, how much it counts
        let rows: Vec<(Vec<Vec<f32>>, Vec<f32>, f32)> = shots
            .par_iter()
            .enumerate()
            .map(|(k, shot)| {
                let mut v = seen(dir, &photos[shot.photo], shot.way).with_context(|| photos[shot.photo].name.clone())?;
                // (what decisions say that were not made of it)
                let mut p = vec![];
                if stage > 0 {
                    p = said(&made[shot.fold][set * STAGES..], &v);
                    v.l.all.extend(asked_again(&v.s, &v.e, &p))
                }
                let mut d = Dice(k as u64 * 17 + stage as u64 + set as u64 * 1_000_003);
                let of = |m: u8| -> Vec<usize> { (0..v.marks.len()).filter(|i| v.marks[*i] == m).collect() };
                let mut at: Vec<usize> = vec![];
                // as many of the one as of the other; a third more of where they meet, and of what was said wrongly
                let mut add = |sides: [Vec<usize>; 2], n: usize, least: usize| for q in 0..n {
                    let side = if sides[q % 2].len() > least { &sides[q % 2] } else if least == 0 { &sides[1 - q % 2] } else { continue };
                    if !side.is_empty() { at.push(side[d.pick(side.len())]) }
                };
                add([of(LIKE_NONE), of(LIKE_SKY)], ROWS / 3, 20);
                add([of(NONE), of(SKY)], ROWS, 0);
                if stage > 0 {
                    let wrong = |m: u8| -> Vec<usize> { of(m).into_iter().filter(|i| (p[*i] > 0.5) != (m == SKY)).collect() };
                    add([wrong(NONE), wrong(SKY)], ROWS / 3, 5)
                }
                let x = v.l.all.iter().map(|c| at.iter().map(|i| c[*i]).collect()).collect();
                Ok((x, at.iter().map(|i| (v.marks[*i] > UNSAID) as u8 as f32).collect(), if shot.way == 0 { 1.0 } else { 0.6 }))
            })
            .collect::<Result<_>>()?;
        for k in 0..=FOLDS {
            let of: Vec<_> = rows.iter().zip(&shots).filter(|x| k == FOLDS || x.1.fold != k).map(|x| x.0).collect();
            let x = (0..of[0].0.len()).into_par_iter().map(|c| of.iter().flat_map(|r| r.0[c].iter().copied()).collect()).collect();
            let y = of.iter().flat_map(|r| r.1.iter().copied()).collect();
            let w = of.iter().flat_map(|r| vec![r.2; r.1.len()]).collect();
            made[k].push(forest(&Rows::new(x, y, w), TREES, 0.15, 60.0, 0.5, set as u64))
        }
        println!("set {set}, stage {stage}: {} columns, {:.0} s", rows[0].0.len(), t0.elapsed().as_secs_f64())
    }
    let mut b = vec![];
    made[FOLDS].iter().for_each(|f| f.write(&mut b));
    std::fs::write(out, &b)?;
    println!("{} bytes", b.len());
    // how good it is on photos that it was not made of: the share of what was marked by hand that is said wrongly
    let show = std::env::var("SHOW").ok();
    let mut wrong: Vec<f64> = shots
        .par_iter()
        .filter(|s| s.way == 0)
        .map(|shot| {
            let v = seen(dir, &photos[shot.photo], 0)?;
            let sets: Vec<Vec<f32>> = made[shot.fold].chunks(STAGES).map(|f| said(f, &v)).collect();
            let p: Vec<f32> = (0..sets[0].len()).map(|i| sets.iter().map(|s| s[i]).sum::<f32>() / SETS as f32).collect();
            if let Some(d) = &show {
                let mut o = format!("P5\n{} {}\n255\n", v.s.w, v.s.h).into_bytes();
                o.extend(p.iter().map(|v| (v * 255.0).round() as u8));
                std::fs::write(format!("{d}/{}.pgm", photos[shot.photo].name), o)?
            }
            let at: Vec<usize> = (0..p.len()).filter(|i| [SKY, NONE].contains(&v.marks[*i])).collect();
            Ok(at.iter().filter(|i| (p[**i] > 0.5) != (v.marks[**i] == SKY)).count() as f64 / at.len().max(1) as f64)
        })
        .collect::<Result<_>>()?;
    wrong.sort_by(f64::total_cmp);
    println!("others: {:.2} % wrong; more than 3 % of {} photos, more than 10 % of {}", 100.0 * wrong.iter().sum::<f64>() / wrong.len() as f64, wrong.iter().filter(|v| **v > 0.03).count(), wrong.iter().filter(|v| **v > 0.1).count());
    Ok(())
}
