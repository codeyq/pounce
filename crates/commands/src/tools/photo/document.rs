//! Photos for documents: somebody before an even ground, as passports, visas and forms ask for.
use super::*;
use pn_vision::frames::Picture;
use pn_vision::portrait::{self, Form, Sitter};
use std::sync::Arc;

/// Its name, English and Chinese, how many millimetres it has, and where the head is (`Form`).
pub struct Kind {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub mm: [u32; 2],
    form: Form,
}
const fn kind(id: &'static str, en: &'static str, zh: &'static str, mm: [u32; 2], px: [u32; 2], head: f32, above: f32) -> Kind {
    Kind { id, en, zh, mm, form: Form { w: px[0], h: px[1], head, above } }
}
/// 300 dots to an inch.
pub const KINDS: &[Kind] = &[
    kind("one_inch", "One inch, 25 × 35 mm", "一寸 25 × 35 mm", [25, 35], [295, 413], 0.62, 0.09),
    kind("two_inch", "Two inches, 35 × 49 mm", "二寸 35 × 49 mm", [35, 49], [413, 579], 0.6, 0.1),
    kind("passport", "Passport of China, 33 × 48 mm", "中国护照 33 × 48 mm", [33, 48], [390, 567], 0.63, 0.085),
    kind("visa", "Visa, 35 × 45 mm", "签证 35 × 45 mm", [35, 45], [413, 531], 0.72, 0.09),
    kind("us_visa", "Visa of the USA, 51 × 51 mm", "美国签证 51 × 51 mm", [51, 51], [600, 600], 0.6, 0.13),
    kind("licence", "Driving licence of China, 22 × 32 mm", "驾驶证 22 × 32 mm", [22, 32], [260, 378], 0.62, 0.09),
    kind("avatar", "Avatar, square", "头像（方形）", [85, 85], [1000, 1000], 0.5, 0.14),
];
/// Colours of the ground.
pub const GROUNDS: &[(&str, [u8; 3])] = &[("white", [255, 255, 255]), ("blue", [67, 142, 219]), ("red", [213, 25, 33]), ("grey", [225, 227, 230]), ("black", [0, 0, 0])];
pub const IDS: &[&str] = &["one_inch", "two_inch", "passport", "visa", "us_visa", "licence", "avatar"];
pub const GROUND: &[&str] = &["white", "blue", "red", "grey", "black"];
/// Nothing is looked at larger than this: it is many times what is written.
const LONG: f64 = 2000.0;

/// What is known of a photo, kept for the next question about it.
type Known = (Id, u64, Arc<(Picture, Option<Sitter>)>);
static LAST: parking_lot::Mutex<Option<Known>> = parking_lot::Mutex::new(None);

fn known(app: &App, p: &ProjectRef, s: &SequenceRef, c: &Clip) -> Result<Arc<(Picture, Option<Sitter>)>> {
    let m = p.media.get(&c.media).with_context(|| format!("media:{}", c.media))?;
    // (what it looks like is all that matters)
    let key = pn_base::hash64(format!("{:?} {:?} {:?} {}", c.grade, c.video, c.input, m.path).as_bytes(), 0);
    if let Some((id, k, v)) = &*LAST.lock() && (*id, *k) == (c.id, key) {
        return Ok(v.clone());
    }
    let i = proof::small(app, p, s, c, m, (LONG, LONG), "srgb")?;
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [p[0], p[1], p[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
    let pic = Picture::from_rgb(i.w, i.h, &rgb);
    let who = portrait::sitter(&pic)?;
    let v = Arc::new((pic, who));
    *LAST.lock() = Some((c.id, key, v.clone()));
    Ok(v)
}
fn made(app: &App, p: &ProjectRef, s: &SequenceRef, c: &Clip, k: &Kind, ground: [u8; 3]) -> Result<pn_media::Image> {
    let v = known(app, p, s, c)?;
    let name = || p.media.get(&c.media).map_or("", |m| m.name.as_str()).to_string();
    let who = v.1.as_ref().with_context(|| format!("no face is seen in '{}'", name()))?;
    let o = portrait::made(&v.0, who, &k.form, ground).with_context(|| format!("'{}'", name()))?;
    Ok(pn_media::Image { w: o.w, h: o.h, px: o.bgra.chunks_exact(4).map(|c| [c[2] as f32 / 255.0, c[1] as f32 / 255.0, c[0] as f32 / 255.0, 1.0]).collect(), color_space: "srgb".into() })
}
/// The same for the window, by the names of both.
pub fn seen(app: &App, clip: Id, document: &str, ground: &str) -> Result<pn_media::Image> {
    let p = app.project();
    let (s, c) = albums(&p).find_map(|s| Some((s, s.clip(clip)?))).with_context(|| format!("clip:{clip} is in no album"))?;
    let k = KINDS.iter().find(|k| k.id == document).unwrap_or(&KINDS[0]);
    let g = GROUNDS.iter().find(|g| g.0 == ground).unwrap_or(&GROUNDS[0]).1;
    pn_gpu::autorelease(|| made(app, &p, s, c, k, g))
}
/// A JPEG that says 300 dots to an inch.
fn jpeg(i: &pn_media::Image) -> Result<Vec<u8>> {
    let mut b = pn_media::encode_image(i, ImageFormat::Jpeg, 0.95)?;
    if let Some(at) = b.windows(5).take(64).position(|w| w == b"JFIF\0").filter(|at| at + 12 < b.len()) {
        // (version, then the unit and how many of it across and down)
        b[at + 7..at + 12].copy_from_slice(&[1, 1, 44, 1, 44])
    }
    Ok(b)
}
/// As many as go onto a paper of six by four inches, with lines to cut along.
fn sheet(i: &pn_media::Image) -> pn_media::Image {
    let fit = |w: u32, h: u32| ((w - 40) / (i.w + 12)) * ((h - 40) / (i.h + 12));
    let (w, h) = if fit(1800, 1200) >= fit(1200, 1800) { (1800, 1200) } else { (1200, 1800) };
    let (nx, ny) = (((w - 40) / (i.w + 12)).max(1), ((h - 40) / (i.h + 12)).max(1));
    let (tw, th) = (nx * (i.w + 12) - 12, ny * (i.h + 12) - 12);
    let mut px = vec![[1.0f32; 4]; (w * h) as usize];
    for n in 0..nx * ny {
        let (x0, y0) = ((w - tw) / 2 + n % nx * (i.w + 12), (h - th) / 2 + n / nx * (i.h + 12));
        for y in 0..i.h + 2 {
            for x in 0..i.w + 2 {
                let edge = x == 0 || y == 0 || x == i.w + 1 || y == i.h + 1;
                let v = if edge { [0.75, 0.75, 0.75, 1.0] } else { i.px[((y - 1) * i.w + x - 1) as usize] };
                px[((y0 + y - 1) * w + x0 + x - 1) as usize] = v
            }
        }
    }
    pn_media::Image { w, h, px, color_space: "srgb".into() }
}
pub(super) fn document(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let list: Vec<Photo> = photos(&p, a)?.into_iter().filter(|x| x.1.enabled).collect();
    ensure!(!list.is_empty(), "there is no photo in it, or every one is rejected");
    ensure!(list.len() <= 50, "50 photos at once at the most; these are {}", list.len());
    let folder = abs_path(a.need("folder")?);
    let k = KINDS.iter().find(|k| Some(k.id) == a.str("document").or(Some("one_inch"))).context("document")?;
    let g = GROUNDS.iter().find(|g| Some(g.0) == a.str("background").or(Some("white"))).context("background")?;
    let print = a.bool("sheet") == Some(true) && k.id != "avatar";
    let mut names: Vec<[PathBuf; 2]> = vec![];
    for x in &list {
        let m = p.media.get(&x.1.media).with_context(|| format!("media:{}", x.1.media))?;
        let stem = std::path::Path::new(&m.name).file_stem().map_or(m.name.clone(), |s| s.to_string_lossy().into_owned());
        let one = folder.join(format!("{stem}_{}.jpg", k.id));
        // (two photos of one name, of two cards)
        let stem = if names.iter().any(|n| n[0] == one) { format!("{stem}-{}", x.1.id) } else { stem };
        let v = [folder.join(format!("{stem}_{}.jpg", k.id)), folder.join(format!("{stem}_{}_sheet.jpg", k.id))];
        v.iter().take(1 + print as usize).try_for_each(|f| crate::files::may_put(app, a, f))?;
        names.push(v)
    }
    let mut out = vec![];
    for (n, (x, f)) in list.iter().zip(&names).enumerate() {
        ensure!(!(c.cancelled)(), "cancelled");
        (c.progress)(n as f64 / list.len() as f64, "making photos for documents");
        let i = pn_gpu::autorelease(|| made(app, &p, &x.0, &x.1, k, g.1))?;
        let files: Vec<(&PathBuf, Vec<u8>)> = if print { vec![(&f[0], jpeg(&i)?), (&f[1], jpeg(&sheet(&i))?)] } else { vec![(&f[0], jpeg(&i)?)] };
        crate::makers::photos_of(&p, [(&*x.0, &*x.1)].into_iter(), || files.iter().try_for_each(|(f, b)| crate::files::put(app, a, f, b)))?;
        out.push(json!({"clip": cid(x.1.id), "files": files.iter().map(|f| f.0).collect::<Vec<_>>(), "size": [i.w, i.h]}))
    }
    Ok(json!({"photos": out, "folder": folder, "document": k.id, "mm": k.mm, "background": g.0}).into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn papers_are_full() {
        assert!(KINDS.iter().map(|k| k.id).eq(IDS.iter().copied()) && GROUNDS.iter().map(|g| g.0).eq(GROUND.iter().copied()));
        for k in KINDS.iter().filter(|k| k.id != "avatar") {
            // (300 dots to an inch, to a millimetre or so)
            for (mm, px) in k.mm.iter().zip([k.form.w, k.form.h]) {
                assert!((*mm as f64 / 25.4 * 300.0 - px as f64).abs() < 6.0, "{} {mm} {px}", k.id)
            }
            let i = pn_media::Image { w: k.form.w, h: k.form.h, px: vec![[0.2, 0.4, 0.8, 1.0]; (k.form.w * k.form.h) as usize], color_space: "srgb".into() };
            let s = sheet(&i);
            let n = s.px.iter().filter(|p| p[2] == 0.8).count() as u32 / (i.w * i.h);
            assert!(n >= if k.id == "us_visa" { 2 } else { 4 } && matches!((s.w, s.h), (1800, 1200) | (1200, 1800)), "{}: {n}", k.id)
        }
        let b = jpeg(&pn_media::Image { w: 16, h: 16, px: vec![[0.5; 4]; 256], color_space: "srgb".into() }).unwrap();
        let at = b.windows(5).position(|w| w == b"JFIF\0").expect("a JFIF head");
        assert_eq!(b[at + 7..at + 12], [1, 1, 44, 1, 44]);
    }
}
