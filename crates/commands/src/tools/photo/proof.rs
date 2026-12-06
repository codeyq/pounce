//! How a photo will look where it goes: in a smaller colour space, or on the paper of a printer by its ICC profile; and how much of it is lost there.
use super::*;
use pn_media::Image;
use std::path::Path;

/// Steps of each colour in the table that stands for a profile.
const N: usize = 33;
/// How such a table is made: another way gives another file.
const MADE: u64 = 2;
/// Codes by which a colour may be another one before that is seen.
const SEEN: f32 = 0.035;
/// The space in which photos are looked at for colours that a smaller one has not.
pub const WIDE: &str = "rec2020";

/// Profiles of printers that this Mac knows: their names and files.
pub fn profiles() -> Vec<(String, PathBuf)> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut v = vec![];
    for (d, deep) in [(home.join("Library/ColorSync/Profiles"), 2), (PathBuf::from("/Library/ColorSync/Profiles"), 2), (PathBuf::from("/Library/Printers"), 7), (PathBuf::from("/System/Library/ColorSync/Profiles"), 0)] {
        look(&d, deep, &mut v)
    }
    v.sort_by(|a, b| pn_engine::files::natural_cmp(&a.0, &b.0));
    v.dedup_by(|a, b| a.0 == b.0);
    v
}
fn look(d: &Path, deep: u32, out: &mut Vec<(String, PathBuf)>) {
    let Ok(r) = std::fs::read_dir(d) else { return };
    for e in r.flatten().take(2000) {
        let p = e.path();
        if deep > 0 && e.file_type().is_ok_and(|t| t.is_dir()) {
            look(&p, deep - 1, out)
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("icc") || x.eq_ignore_ascii_case("icm")) && is_printer(&p) {
            out.push((p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), p))
        }
    }
}
/// The head of a profile says what it is of (ICC.1, 7.2: class at byte 12, signature at byte 36).
fn is_printer(p: &Path) -> bool {
    pn_base::bounded::head(p, 40).is_ok_and(|b| b.len() == 40 && &b[12..16] == b"prtr" && &b[36..40] == b"acsp")
}
pub(super) fn icc(path: &str) -> Result<Vec<u8>> {
    let p = match profiles().into_iter().find(|x| x.0 == path) {
        Some(x) => x.1,
        None => abs_path(path),
    };
    ensure!(p.is_file(), "profile: there is no '{path}'. Those of printers here: {}", profiles().iter().map(|x| x.0.as_str()).take(12).collect::<Vec<_>>().join(", "));
    Ok(pn_base::bounded::read(&p, 64 << 20)?)
}
/// How colours look on paper, and how they would if it had all of them (its black is no deeper than its ink).
fn on_paper(i: &Image, icc: &[u8]) -> Result<(Image, Image)> {
    let (_, v) = pn_media::to_profile(i, icc, false)?;
    Ok((pn_media::from_profile(i.w, i.h, &v, icc, &i.color_space)?, pn_media::paler(i, pn_media::darkest(icc)?)))
}
/// A LUT file that shows pictures of a space as they will be on paper. `mark`: what is another colour there is grey. It is made once.
pub fn lut(profile: &Path, space: &str, mark: bool) -> Result<PathBuf> {
    let icc = pn_base::bounded::read(profile, 64 << 20)?;
    let name = format!("{:016x}{}.cube", hash64(&icc, hash64(space.as_bytes(), MADE)), if mark { "-lost" } else { "" });
    let dir = support_dir().join("Proofs");
    let file = dir.join(name);
    if file.is_file() {
        return Ok(file);
    }
    let step = |i: usize| i as f32 / (N - 1) as f32;
    let i = Image { w: (N * N) as u32, h: N as u32, px: (0..N * N * N).map(|i| [step(i % N), step(i / N % N), step(i / (N * N)), 1.0]).collect(), color_space: space.into() };
    let (out, all) = on_paper(&i, &icc)?;
    let mut t = format!("LUT_3D_SIZE {N}\n");
    for (a, b) in all.px.iter().zip(&out.px) {
        let c = if mark && far(a, b) > SEEN * 2.0 { [0.44; 3] } else { [b[0], b[1], b[2]] };
        t += &format!("{:.6} {:.6} {:.6}\n", c[0], c[1], c[2])
    }
    std::fs::create_dir_all(&dir)?;
    pn_base::write_atomic(&file, t.as_bytes())?;
    Ok(file)
}
fn far(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max)
}
/// A photo, as small as is asked for, with what lies over it.
pub(super) fn small(app: &App, p: &ProjectRef, s: &SequenceRef, c: &Clip, m: &MediaItem, most: (f64, f64), space: &str) -> Result<Image> {
    let l = Lies::of(s, c, m);
    let ((w, h), [x0, y0, x1, y1]) = (l.whole(), l.window().map(|v| v as f64));
    let k = (most.0 / (x1 - x0)).min(most.1 / (y1 - y0)).min(1.0);
    // (near its own size it is made at that: nothing is sampled twice)
    if k > 0.6 {
        let (plan, part) = drawing(p, s, c, m, Some(space))?;
        let to = [part[2], part[3]].map(|n| ((n as f64 * k).round() as u32).max(1));
        let mut i = Smaller::new([part[2], part[3]], to, space);
        let lacks = app.engine.picture_rows(&plan, pn_gpu::fmt::RGBA32F, part, &mut |from, px| i.put(from, px))?.1;
        ensure!(lacks.is_empty(), "'{}' cannot be read: {}", m.name, lacks[0].text);
        return Ok(i.done());
    }
    let (fw, fh) = (((w as f64 * k).round() as u32).max(16), ((h as f64 * k).round() as u32).max(16));
    let o = RenderOpts { quality: Quality::High, exact: true, output: Some(space.into()), ..RenderOpts::new(fw, fh) };
    let pic = app.engine.picture_in(&Plan::build(p, s, moment(s, c), &o), pn_gpu::fmt::RGBA32F)?;
    ensure!(pic.lacks.is_empty(), "'{}' cannot be read: {}", m.name, pic.lacks[0].text);
    let i = pic.image;
    // (whole pixels of the photo only: its border is mixed with what lies beside it)
    let cut = |a: f64, b: f64, n: u32, full: u32| { let k = n as f64 / full as f64; let (a, b) = ((a * k).ceil() as u32, (b * k).floor() as u32); (a.min(n - 1), b.clamp(a.min(n - 1) + 1, n)) };
    let ((x0, x1), (y0, y1)) = (cut(x0, x1, i.w, w), cut(y0, y1, i.h, h));
    let px = (y0..y1).flat_map(|y| i.px[(y * i.w + x0) as usize..(y * i.w + x1) as usize].iter().copied()).collect();
    Ok(Image { w: x1 - x0, h: y1 - y0, px, color_space: space.into() })
}
/// Percent of a photo that looks otherwise there.
fn lost(i: &Image, to: &To) -> Result<f64> {
    let n = match to {
        To::Space(g) => {
            let of = pn_color::space(&i.color_space);
            let m = of.gamut.to(*g);
            i.px.iter().filter(|p| { let l = m.apply([0, 1, 2].map(|c| of.tf.decode(p[c] as f64))); l.iter().any(|v| *v < -0.002) }).count()
        }
        To::Paper(icc) => {
            let (out, all) = on_paper(i, icc)?;
            out.px.iter().zip(&all.px).filter(|(a, b)| far(a, b) > SEEN * 2.0).count()
        }
    };
    Ok(round(n as f64 * 100.0 / i.px.len().max(1) as f64, 1))
}
enum To {
    Space(pn_color::Gamut),
    Paper(Vec<u8>),
}
pub(super) fn proof(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    if a.get("ids").is_none() && a.get("album").is_none() {
        let v: Vec<Value> = profiles().into_iter().map(|(n, p)| json!({"profile": n, "path": p})).collect();
        return Ok(json!({"printers": v}).into());
    }
    let p = app.project();
    let list = photos(&p, a)?;
    ensure!(!list.is_empty(), "there is no photo in it");
    ensure!(a.get("space").is_none() || a.get("profile").is_none(), "space or profile, not both");
    let to = match a.str("profile") {
        Some(f) => To::Paper(icc(f)?),
        None => {
            let s = a.str("space").unwrap_or("srgb");
            let d = pn_color::find_space(s).with_context(|| format!("there is no colour space '{s}'"))?;
            ensure!(d.cat == pn_color::Category::Display, "space: {} is none of a display", d.id);
            To::Space(d.space.gamut)
        }
    };
    // (what paper has not is held against what a good display shows)
    let space = if matches!(to, To::Space(_)) { WIDE } else { "display-p3" };
    let rows = all_of(c, list.len(), "proofing", &|i| {
        let (s, k) = &list[i];
        let m = p.media.get(&k.media).with_context(|| format!("media:{}", k.media))?;
        let pic = small(app, &p, s, k, m, (800.0, 800.0), space)?;
        Ok(json!({"clip": cid(k.id), "lost_percent": lost(&pic, &to)?}))
    })?;
    Ok(json!({"photos": rows}).into())
}
