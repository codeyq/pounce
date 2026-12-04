//! Masks of what was picked in a Cryptomatte: the file is read once and kept, a mask is the sum of the coverages of the things picked.
use crate::*;
use pn_media::Cryptomatte;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pick {
    pub path: String,
    /// "": the first one of the file.
    pub layer: String,
    /// Names, or ids of eight hexadecimal digits.
    pub picked: Vec<String>,
    /// When the file was written.
    pub written: u64,
}
impl Pick {
    pub fn text(&self) -> String {
        format!("{} {} {:?} {}", self.path, self.layer, self.picked, self.written)
    }
}
/// The picture files of a media item, in order: those of a sequence, whether it is named by a pattern or by one of its files; else the file itself. Read again when the
/// folder changed.
pub fn pictures(m: &MediaItem) -> Arc<Vec<PathBuf>> {
    type Kept = Vec<(String, u64, Arc<Vec<PathBuf>>)>;
    static KEPT: Mutex<Kept> = Mutex::new(Vec::new());
    let path = Path::new(&m.path);
    if m.info.container != "image_sequence" && pn_base::numbered::Numbered::pattern(path).is_none() {
        return Arc::new(vec![path.to_path_buf()]);
    }
    let how = m.source();
    let key = format!("{} {how:?}", m.path);
    let when = path.parent().map_or(0, |d| written(&d.to_string_lossy()));
    let mut g = KEPT.lock();
    if let Some(x) = g.iter().find(|x| x.0 == key && x.1 == when) {
        return x.2.clone();
    }
    let all = Arc::new(pn_media::pictures_of(path, &how).unwrap_or_default());
    g.retain(|x| x.0 != key);
    if g.len() >= 16 {
        g.remove(0);
    }
    g.push((key, when, all.clone()));
    all
}
/// The picture file that a media item shows at a time of its own; a sequence that has none has no file.
pub fn picture_at(m: &MediaItem, t: Time, rate: FrameRate) -> Option<PathBuf> {
    let all = pictures(m);
    let rate = m.info.video.first().map_or(rate, |v| v.rate);
    // (the one that is there at that time, as a loader shows it: not the next one from the middle of it on)
    let i = rate.to_frame(t).max(0) as usize;
    all.get(i.min(all.len().checked_sub(1)?)).cloned()
}
/// When a file was written, and how long it is: another file is another number. For a render that holds it, what it was then.
pub(crate) fn written(path: &str) -> u64 {
    let held = crate::held::now().and_then(|h| h.named(Path::new(path)));
    held.map_or_else(|| written_now(path), |n| n.1)
}
pub(crate) fn written_now(path: &str) -> u64 {
    std::fs::metadata(path).ok().map_or(0, |m| {
        let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
        hash64(&[t.to_le_bytes(), m.len().to_le_bytes()].concat(), 0x6372)
    })
}
/// The Cryptomatte of a file; the last few are kept, and for a render those of stills that it asked for (`hold`).
pub fn of(path: &Path) -> Result<Arc<Cryptomatte>> {
    if let Some(x) = crate::held::now().and_then(|h| h.crypto.lock().get(path).cloned()) {
        return Ok(x);
    }
    of_now(path)
}
/// A still is one state for a render.
pub(crate) fn hold(path: &str) {
    let path = Path::new(path);
    if let Some(h) = crate::held::now().filter(|h| !h.crypto.lock().contains_key(path))
        && let Ok(x) = of_now(path)
    {
        h.name(path);
        h.crypto.lock().insert(path.into(), x);
    }
}
fn of_now(path: &Path) -> Result<Arc<Cryptomatte>> {
    type Kept = Vec<(String, u64, Arc<Cryptomatte>)>;
    static KEPT: Mutex<Kept> = Mutex::new(Vec::new());
    let key = path.to_string_lossy().to_string();
    let when = written_now(&key);
    if let Some(x) = KEPT.lock().iter().find(|x| x.0 == key && x.1 == when) {
        return Ok(x.2.clone());
    }
    let c = Arc::new(pn_media::cryptomatte(path)?);
    let mut k = KEPT.lock();
    k.retain(|x| x.0 != key);
    k.push((key, when, c.clone()));
    if k.len() > 4 {
        k.remove(0);
    }
    Ok(c)
}
/// The names of a list: between commas, or one to a line. One that has commas itself stands between quotation marks (which are doubled inside of it).
pub fn picked(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = text;
    while !rest.is_empty() {
        rest = rest.trim_start_matches([' ', '\t', '\r', ',', '\n']);
        let (name, after) = quoted(rest).unwrap_or_else(|| {
            let end = rest.find([',', '\n']).unwrap_or(rest.len());
            (rest[..end].trim().to_string(), &rest[end..])
        });
        if !name.is_empty() {
            out.push(name)
        }
        rest = after
    }
    out
}
/// A name between quotation marks, and what is behind it.
fn quoted(s: &str) -> Option<(String, &str)> {
    let mut name = String::new();
    let mut rest = s.strip_prefix('"')?;
    loop {
        let end = rest.find('"')?;
        name.push_str(&rest[..end]);
        rest = &rest[end + 1..];
        match rest.strip_prefix('"') {
            Some(more) => {
                name.push('"');
                rest = more
            }
            None => break,
        }
    }
    let after = rest.trim_start_matches([' ', '\t', '\r']);
    (after.is_empty() || after.starts_with([',', '\n'])).then_some((name, after))
}
/// The text of a list.
pub fn list_text(names: &[String]) -> String {
    let one = |n: &String| match n.contains([',', '\n', '"']) || n.trim() != n {
        true => format!("\"{}\"", n.replace('"', "\"\"")),
        false => n.clone(),
    };
    names.iter().map(one).collect::<Vec<_>>().join(", ")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_picture_is_there_until_the_next_one() {
        let dir = std::env::temp_dir().join(format!("pn-crypto-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |k: i64| dir.join(format!("shot.{k:04}.exr"));
        for k in (1..=24).filter(|k| *k != 9) {
            std::fs::write(file(k), b"x").unwrap();
        }
        let rate = FrameRate::new(24, 1);
        let v = pn_model::VideoStream { rate, frames: 24, ..Default::default() };
        let mut m = MediaItem { path: file(1).to_string_lossy().into(), info: pn_model::MediaInfo { container: "image_sequence".into(), video: vec![v], ..Default::default() }, ..Default::default() };
        m.info.meta.insert("sequence.first".into(), "1".into());
        for (of, n) in [(rate, 24), (FrameRate::new(25, 1), 25), (FrameRate::new(60, 1), 60), (FrameRate::new(24000, 1001), 23)] {
            for k in 0..n {
                let t = of.from_frame(k);
                // (a gap is the one before it)
                let want = match rate.to_frame(t).min(23) + 1 {
                    9 => 8,
                    i => i,
                };
                assert_eq!(picture_at(&m, t, rate), Some(file(want)), "{of:?} {k}");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn names_are_lists_and_lists_are_names() {
        let v = ["car, red", "地板", "a \"b\" c", "\"", " spaces ", "/scene/car/wheel", "x\ny", "\"q\", r"].map(String::from).to_vec();
        assert_eq!(picked(&list_text(&v)), v);
        assert_eq!(picked("a, b\nc,, d "), ["a", "b", "c", "d"]);
        assert_eq!(picked("12ab34cd"), ["12ab34cd"]);
        // a mark that is not closed is one of the name
        assert_eq!(picked("\"a, b"), ["\"a", "b"]);
        assert_eq!(picked("\"a\"b, c"), ["\"a\"b", "c"]);
        assert!(picked(" , \n").is_empty());
    }
}
/// The mask over a region of the frame: the picture fitted into the frame as a loader fits it.
pub(crate) fn mask(p: &Pick, rect: [i32; 4], frame: [i32; 4], q: &Queue) -> Result<Tex> {
    let c = of(Path::new(&p.path))?;
    let l = match p.layer.as_str() {
        "" => c.layers.first(),
        n => c.layers.iter().find(|l| l.name == n),
    };
    let l = l.with_context(|| format!("there is no Cryptomatte '{}': {}", p.layer, c.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join(", ")))?;
    let ids: HashSet<u32> = p.picked.iter().filter_map(|n| l.id_of(n)).collect();
    let cover = l.coverage(&ids);
    let (w, h) = (c.width as usize, c.height as usize);
    let (fw, fh) = (frame[2] as f64, frame[3] as f64);
    let k = (fw / w as f64).min(fh / h as f64);
    let (ox, oy) = ((fw - w as f64 * k) * 0.5, (fh - h as f64 * k) * 0.5);
    let same = (k - 1.0).abs() < 1e-9 && ox.fract() == 0.0 && oy.fract() == 0.0;
    let read = |x: i64, y: i64| if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 { 0.0 } else { cover[y as usize * w + x as usize] };
    let mut px = Vec::with_capacity((rect[2] * rect[3]) as usize);
    for y in 0..rect[3] {
        for x in 0..rect[2] {
            let (sx, sy) = (((rect[0] + x) as f64 + 0.5 - ox) / k, ((rect[1] + y) as f64 + 0.5 - oy) / k);
            let v = if same {
                read(sx.floor() as i64, sy.floor() as i64)
            } else if k < 1.0 {
                // smaller: the mean of what a pixel covers
                let half = 0.5 / k;
                let (mut sum, mut all) = (0.0f64, 0.0);
                for j in (sy - half).floor() as i64..(sy + half).ceil() as i64 {
                    let wy = ((j + 1) as f64).min(sy + half) - (j as f64).max(sy - half);
                    for i in (sx - half).floor() as i64..(sx + half).ceil() as i64 {
                        let wx = ((i + 1) as f64).min(sx + half) - (i as f64).max(sx - half);
                        sum += wx * wy * read(i, j) as f64;
                        all += wx * wy
                    }
                }
                (sum / all.max(1e-12)) as f32
            } else {
                let (bx, by) = ((sx - 0.5).floor(), (sy - 0.5).floor());
                let (tx, ty) = ((sx - 0.5 - bx) as f32, (sy - 0.5 - by) as f32);
                let (i, j) = (bx as i64, by as i64);
                let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
                mix(mix(read(i, j), read(i + 1, j), tx), mix(read(i, j + 1), read(i + 1, j + 1), tx), ty)
            };
            px.push(half::f16::from_f32(v))
        }
    }
    Ok(q.texture_from(rect[2] as u32, rect[3] as u32, fmt::R16F, bytemuck::cast_slice(&px)))
}
