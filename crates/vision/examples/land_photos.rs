//! Makes the decisions for landscapes (crates/vision/src/land/trees.bin) of photos that were marked by hand: examples/land/photos.txt says which they are, where they are from and what was
//! marked.
//!
//! `land_photos DIR OUT` (DIR: the photos, NAME.jpg). What the system says of a photo is asked once and kept in DIR/said: the same photos and the same answers make the same file.
//! `MARKS=FILE`: other marks. `SHOW=DIR2`: what is said of every photo by decisions that were not made of it.
use pn_base::*;
use pn_vision::apple;
use pn_vision::frames::Picture;
use pn_vision::geom::Box2;
use pn_vision::land::{KINDS, STAGES, SKY, Said, WATER, WORDS, asked, asked_again, parts, said};
use pn_vision::sky::look::{Looks, Small, small};
use pn_vision::sky::scene::{Edges, LEAK, STEP};
use pn_vision::sky::trees::Forest;
use rayon::prelude::*;
#[path = "sky/grow.rs"]
mod grow;
use grow::{Dice, Rows, forest};

/// Ways of every photo beside itself (the last is by a lake, if it can be), parts that are left out in turn, rows of every photo.
const WAYS: usize = 4;
const FOLDS: usize = 4;
const ROWS: usize = 400;
const TREES: usize = 70;
const LETTERS: &str = "WVBMGRSO";
const UNSAID: u8 = 255;
type Marks = Vec<(Vec<[f32; 2]>, u8)>;
struct Photo {
    name: String,
    /// Outlines in shares of the photo, and what is within them.
    marks: Marks,
}
fn photo(line: &str) -> Result<Photo> {
    let mut v = line.split('|').map(str::trim);
    let name = v.next().unwrap_or_default().to_string();
    let mut marks = vec![];
    for m in v.filter(|m| !m.is_empty() && !m.starts_with("http")) {
        let mut it = m.split_whitespace();
        let k = it.next().unwrap_or_default();
        let kind = if k == "?" { UNSAID } else { LETTERS.find(k).with_context(|| format!("{name}: {m}"))? as u8 };
        let o = it.map(|p| { let (x, y) = p.split_once(',').context("not a point")?; Ok([x.parse::<f32>()? / 100.0, y.parse::<f32>()? / 100.0]) }).collect::<Result<_>>()?;
        marks.push((o, kind))
    }
    Ok(Photo { name, marks })
}
fn within(o: &[[f32; 2]], q: [f32; 2]) -> bool {
    let mut is = false;
    for k in 0..o.len() {
        let (a, b) = (o[k], o[(k + 1) % o.len()]);
        if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0] { is = !is }
    }
    is
}
fn at(m: &Marks, q: [f32; 2]) -> u8 {
    m.iter().rev().find(|m| within(&m.0, q)).map_or(UNSAID, |m| m.1)
}
/// A part of a photo (left, top, width, height in shares of it), the other way round or not; and where a lake begins (a share of the height of it).
struct Way {
    part: [f32; 4],
    flip: bool,
    lake: f32,
}
const WHOLE: Way = Way { part: [0.0, 0.0, 1.0, 1.0], flip: false, lake: 2.0 };
/// What was marked at every place of the small picture; where two marks meet nothing.
fn marked(p: &Photo, way: &Way, s: &Small) -> Vec<u8> {
    (0..s.w * s.h)
        .map(|i| {
            let mut v = [0.2f32, 0.8].into_iter().flat_map(|a| [0.2f32, 0.8].map(|b| (a, b))).map(|(a, b)| {
                let (x, y) = (((i % s.w) as f32 + a) / s.w as f32, ((i / s.w) as f32 + b) / s.h as f32);
                if y > way.lake { return WATER as u8 }
                at(&p.marks, [way.part[0] + way.part[2] * if way.flip { 1.0 - x } else { x }, way.part[1] + way.part[3] * y])
            });
            let first = v.next().unwrap_or(UNSAID);
            if v.all(|x| x == first) { first } else { UNSAID }
        })
        .collect()
}
fn load(path: &std::path::Path) -> Result<Picture> {
    let i = pn_media::preview(path, 1280)?;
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
    let (x0, y0) = ((d.next() * (w - cw)) as usize, (d.next() * (h - ch)) as usize);
    let (cw, ch) = ((cw as usize).clamp(32, p.w as usize - x0), (ch as usize).clamp(32, p.h as usize - y0));
    let flip = d.is(0.5);
    let change = d.is(0.75);
    let gain = 2f64.powf(d.of(-1.5, 0.7));
    let tint = [gain * d.of(0.85, 1.18), gain, gain * d.of(0.85, 1.18)];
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
/// The same with a lake: from below the sky on everything above is seen in it once more, upside down, darker, in ripples. None: there is too little sky, or it goes down too far.
fn by_a_lake(p: &Picture, of: &Photo, name: &str) -> Option<(Picture, Way)> {
    let s = small(p);
    let m = marked(of, &WHOLE, &s);
    if m.contains(&(WATER as u8)) || m.iter().filter(|v| **v as usize == SKY).count() * 8 < m.len() {
        return None;
    }
    let ends = (0..s.h).rev().find(|y| m[y * s.w..(y + 1) * s.w].iter().any(|v| *v as usize == SKY))? as f64 / s.h as f64;
    let mut d = Dice(hash64(name.as_bytes(), 11));
    let d = &mut d;
    let (w, h) = (p.w as usize, p.h as usize);
    let shore = ((ends + d.of(0.05, 0.2)) * h as f64) as usize;
    let deep = ((shore as f64 * d.of(0.3, 0.9)) as usize).clamp(8, shore.max(9) - 1);
    if shore < 64 || shore > h {
        return None;
    }
    let (dark, blue, ripple, long) = (d.of(0.55, 0.95), d.of(0.95, 1.1), d.of(0.0, 8.0), d.of(1.5, 9.0));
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
/// What the system says of a picture, asked once: of every part every word that it knows, the root of it in a byte.
fn says(p: &Picture, s: &Small, keep: &std::path::Path, words: &[String]) -> Result<Vec<Said>> {
    let all = parts(s.w, s.h);
    let mut b = std::fs::read(keep).unwrap_or_default();
    if b.len() != all.len() * words.len() {
        b = all
            .par_iter()
            .map(|a| {
                let l: std::collections::HashMap<String, f32> = apple::labels(&p.crop(&Box2::new(a[0], a[1], a[2] - a[0], a[3] - a[1])), 0.0)?.into_iter().collect();
                Ok(words.iter().map(|w| (l.get(w).copied().unwrap_or(0.0).clamp(0.0, 1.0).sqrt() * 255.0).round() as u8).collect::<Vec<_>>())
            })
            .collect::<Result<Vec<_>>>()?
            .concat();
        std::fs::write(keep, &b)?
    }
    let of = WORDS.map(|names| names.iter().filter_map(|n| words.iter().position(|w| w == n)).collect::<Vec<_>>());
    Ok(b.chunks(words.len()).map(|c| std::array::from_fn(|k| of[k].iter().map(|i| (c[*i] as f32 / 255.0).powi(2)).fold(0.0, f32::max))).collect())
}
struct Seen {
    s: Small,
    l: Looks,
    e: Edges,
    marks: Vec<u8>,
}
fn seen(dir: &std::path::Path, p: &Photo, way: usize, words: &[String]) -> Result<Seen> {
    let whole = load(&dir.join(format!("{}.jpg", p.name)))?;
    let name = format!("{}__{way}", p.name);
    let (pic, w) = match way {
        0 => (whole, WHOLE),
        WAYS => by_a_lake(&whole, p, &name).unwrap_or_else(|| otherwise(&whole, &name)),
        _ => otherwise(&whole, &name),
    };
    let s = small(&pic);
    let l = asked(&pic, &s, &says(&pic, &s, &dir.join("said").join(format!("{name}.said")), words)?);
    let marks = marked(p, &w, &s);
    let e = Edges::new(&s, STEP, LEAK);
    Ok(Seen { s, l, e, marks })
}
fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let (dir, out) = (std::path::Path::new(a.get(1).context("land_photos DIR OUT")?), a.get(2).context("land_photos DIR OUT")?);
    std::fs::create_dir_all(dir.join("said"))?;
    let text = std::fs::read_to_string(std::env::var("MARKS").unwrap_or("crates/vision/examples/land/photos.txt".into()))?;
    let photos: Vec<Photo> = text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(photo).collect::<Result<_>>()?;
    let words = apple::known_labels()?;
    let missing: Vec<_> = WORDS.iter().flat_map(|w| w.iter()).filter(|w| !words.iter().any(|x| x == *w)).collect();
    ensure!(missing.is_empty(), "words that the system does not know: {missing:?}");
    let shots: Vec<(usize, usize, usize)> = (0..photos.len() * (WAYS + 1)).map(|k| { let p = k / (WAYS + 1); (p, k % (WAYS + 1), (hash64(photos[p].name.as_bytes(), 3) % FOLDS as u64) as usize) }).collect();
    println!("{} photos, {} pictures", photos.len(), shots.len());
    let mut all: Vec<Seen> = shots.par_iter().map(|x| seen(dir, &photos[x.0], x.1, &words).with_context(|| photos[x.0].name.clone())).collect::<Result<_>>()?;
    let own = all[0].l.all.len();
    println!("{own} columns");
    // of each fold those that were made of the others, and those of all
    let mut made: Vec<Vec<Forest>> = vec![vec![]; FOLDS + 1];
    for stage in 0..STAGES {
        let t0 = std::time::Instant::now();
        // columns, what each row is, how much it counts
        let rows: Vec<(Vec<Vec<f32>>, Vec<u8>, f32)> = all
            .par_iter_mut()
            .enumerate()
            .map(|(k, v)| {
                let shot = shots[k];
                let mut wrong = vec![];
                if stage > 0 {
                    // (what decisions say that were not made of it)
                    let p = said(&made[shot.2], &v.s, &v.e, &mut v.l);
                    wrong = (0..v.marks.len()).filter(|i| v.marks[*i] != UNSAID && p[v.marks[*i] as usize][*i] < 0.4).collect();
                    v.l.all.truncate(own);
                    v.l.all.extend(asked_again(&v.s, &v.e, &p))
                }
                let mut d = Dice(k as u64 * 17 + stage as u64);
                // as many of every kind that there is; a third more of what was said wrongly
                let kinds: Vec<Vec<usize>> = (0..KINDS as u8).map(|m| (0..v.marks.len()).filter(|i| v.marks[*i] == m).collect::<Vec<_>>()).filter(|x| x.len() > 20).collect();
                let mut at: Vec<usize> = if kinds.is_empty() { vec![] } else { (0..ROWS).map(|q| { let x = &kinds[q % kinds.len()]; x[d.pick(x.len())] }).collect() };
                if wrong.len() > 20 { at.extend((0..ROWS / 3).map(|_| wrong[d.pick(wrong.len())])) }
                let x = v.l.all.iter().map(|c| at.iter().map(|i| c[*i]).collect()).collect();
                (x, at.iter().map(|i| v.marks[*i]).collect(), if shot.1 == 0 { 1.0 } else { 0.6 })
            })
            .collect();
        for k in 0..=FOLDS {
            let of: Vec<_> = rows.iter().zip(&shots).filter(|x| k == FOLDS || x.1.2 != k).map(|x| x.0).collect();
            let x: Vec<Vec<f32>> = (0..of[0].0.len()).into_par_iter().map(|c| of.iter().flat_map(|r| r.0[c].iter().copied()).collect()).collect();
            let y: Vec<u8> = of.iter().flat_map(|r| r.1.iter().copied()).collect();
            let w: Vec<f32> = of.iter().flat_map(|r| vec![r.2; r.1.len()]).collect();
            let mut r = Rows::new(x, vec![], w);
            for kind in 0..KINDS as u8 {
                r.y = y.iter().map(|v| (*v == kind) as u8 as f32).collect();
                made[k].push(forest(&r, TREES, 0.15, 60.0, 0.4, kind as u64))
            }
        }
        println!("stage {stage}: {} columns, {:.0} s", rows[0].0.len(), t0.elapsed().as_secs_f64())
    }
    let mut b = vec![];
    made[FOLDS].iter().for_each(|f| f.write(&mut b));
    std::fs::write(out, &b)?;
    println!("{} bytes", b.len());
    // how good it is on photos that it was not made of: of what was marked as a kind what was said of it
    let show = std::env::var("SHOW").ok();
    let sums: Vec<Vec<[f64; KINDS]>> = all
        .par_iter_mut()
        .zip(&shots)
        .filter(|x| x.1.1 == 0)
        .map(|(v, shot)| {
            let name = &photos[shot.0].name;
            v.l.all.truncate(own);
            let p = said(&made[shot.2], &v.s, &v.e, &mut v.l);
            if let Some(d) = &show {
                let mut o: Vec<u8> = [v.s.w as u32, v.s.h as u32].iter().flat_map(|x| x.to_le_bytes()).collect();
                p.iter().for_each(|c| o.extend(c.iter().map(|v| (v * 255.0).round() as u8)));
                std::fs::write(format!("{d}/{name}.land"), o)?
            }
            let mut sum = vec![[0f64; KINDS]; KINDS];
            let n = v.marks.iter().filter(|m| **m != UNSAID).count().max(1) as f64;
            for (i, m) in v.marks.iter().enumerate().filter(|x| *x.1 != UNSAID) {
                let best = (0..KINDS).fold(0, |a, k| if p[k][i] > p[a][i] { k } else { a });
                sum[*m as usize][best] += 1.0 / n
            }
            Ok(sum)
        })
        .collect::<Result<_>>()?;
    println!("what was marked (rows), what was said (columns), in hundredths of a photo over all photos");
    for m in 0..KINDS {
        let row: Vec<f64> = (0..KINDS).map(|k| sums.iter().map(|s| s[m][k]).sum::<f64>()).collect();
        println!("{} {}  found {:.0} %", &LETTERS[m..m + 1], row.iter().map(|v| format!("{:7.2}", v)).collect::<String>(), 100.0 * row[m] / row.iter().sum::<f64>().max(1e-9))
    }
    Ok(())
}
