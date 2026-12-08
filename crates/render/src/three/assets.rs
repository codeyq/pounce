//! Files of things in space as they are drawn: read once, with their pictures, and again when they change.
use super::{From_, Mat, Picture, kind};
use crate::*;
use pn_media::Image;
use pn_three::read::{self, Asset, Source};
use pn_three::{M34, Mesh};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Longest side of a picture on a surface, and pixels of one that is made smaller for it.
const SIDE: u32 = 4096;
const PIXELS: usize = 8192 * 8192;
/// Longest side of a picture that a network of nodes makes, and the side of one that is made of places alone.
const MADE: u32 = 2048;
const RAMP: u32 = 512;
/// Bytes of a picture's file.
const FILE: u64 = 256 << 20;
/// Bytes that all pictures of a file may be: many are smaller ones.
const PICTURES: usize = 512 << 20;
/// Files that are kept, and bytes of them and of what was made of them.
const MOST: usize = 16;
const KEPT: usize = 1536 << 20;

pub struct Loaded {
    pub asset: Asset,
    /// The variants that are chosen, as they are written (`read::usd::Choice::list`).
    pub chosen: String,
    /// What of the file, and of those that it names, it was made of.
    pub stamp: u64,
    files: Vec<PathBuf>,
    beside: u64,
    /// As they are stored, and as light.
    pictures: Vec<[OnceLock<Option<Arc<Image>>>; 2]>,
    side: u32,
    meshes: Mutex<HashMap<(usize, usize, u64), Arc<Mesh>>>,
}
type Kept = Vec<((PathBuf, String), u64, std::result::Result<Arc<Loaded>, String>)>;
fn kept() -> &'static Mutex<Kept> {
    static K: OnceLock<Mutex<Kept>> = OnceLock::new();
    K.get_or_init(Default::default)
}
/// What says that a file is the same one.
pub fn stamp(path: &Path) -> u64 {
    let Ok(m) = std::fs::metadata(path) else { return 0 };
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
    hash64(&[m.len().to_le_bytes(), t.to_le_bytes()].concat(), hash64(path.as_os_str().as_encoded_bytes(), 0x6d6f_646c)).max(1)
}
/// A file was written, or put in its place, after a moment.
fn written_since(path: &Path, t: std::time::SystemTime) -> bool {
    use std::os::unix::fs::MetadataExt;
    // (the date of the change, which nobody sets by hand: one that comes by a rename keeps the date of its content)
    let at = |m: std::fs::Metadata| std::time::UNIX_EPOCH + std::time::Duration::new(m.ctime().max(0) as u64, m.ctime_nsec().clamp(0, 999_999_999) as u32);
    std::fs::metadata(path).is_ok_and(|m| at(m) >= t)
}
/// The same of the files that it names.
fn stamps(files: &[PathBuf]) -> u64 {
    files.iter().fold(0, |h, f| hash64(&stamp(f).to_le_bytes(), h))
}
/// A file, read when it was not yet, or is another one now; for a render, what it was when it was first asked for.
pub fn load(path: &Path) -> Result<Arc<Loaded>> {
    load_chosen(path, "")
}
/// The same with the variants that are chosen of it (`read::usd::Choice::list`).
pub fn load_chosen(path: &Path, chosen: &str) -> Result<Arc<Loaded>> {
    let key = (path.to_path_buf(), chosen.trim().to_string());
    crate::held::once(|h| &h.models, &key, path, || load_now(&key))
}
fn load_now(key: &(PathBuf, String)) -> Result<Arc<Loaded>> {
    let (path, chosen) = (key.0.as_path(), key.1.as_str());
    let mut st = stamp(path);
    ensure!(st != 0, "'{}' is not there", path.display());
    {
        let mut k = kept().lock();
        if let Some(i) = k.iter().position(|x| x.0 == *key && x.1 == st && x.2.as_ref().is_ok_and(|l| stamps(&l.files) == l.beside)) {
            let x = k.remove(i);
            k.push(x.clone());
            return x.2.map_err(|e| anyhow!("{e}"));
        }
        // (what cannot be read is not read for every picture)
        if let Some(e) = k.iter().find(|x| x.0 == *key && x.1 == st).and_then(|x| x.2.as_ref().err()) {
            bail!("{e}")
        }
    }
    let pick = read::usd::Choice::list(chosen)?;
    // one that is being written is read again, until it is whole; so is one of which a file beside it (materials, a layer below, numbers) was written meanwhile: what was
    // read of that is not what it is called by from now on
    let mut began = std::time::SystemTime::now();
    let mut made = read::load_chosen(path, &pick);
    for _ in 0..4 {
        let now = stamp(path);
        let beside = || made.as_ref().is_ok_and(|a| a.files().iter().any(|f| written_since(f, began)));
        if now == 0 || now == st && !beside() {
            break;
        }
        (st, began) = (now, std::time::SystemTime::now());
        made = read::load_chosen(path, &pick)
    }
    let made = made.map(|asset| {
        let pictures = asset.pictures.iter().map(|_| Default::default()).collect();
        let each = PICTURES / size_of::<[f32; 4]>() / asset.pictures.len().max(1);
        let side = (each as f64).sqrt().clamp(64.0, SIDE as f64) as u32;
        let files = asset.files();
        let beside = stamps(&files);
        Arc::new(Loaded { asset, chosen: chosen.into(), stamp: hash64(chosen.as_bytes(), hash64(&beside.to_le_bytes(), st)), files, beside, pictures, side, meshes: Default::default() })
    });
    let made = made.map_err(|e| format!("{e:#}"));
    let mut k = kept().lock();
    k.retain(|x| x.0 != *key);
    k.push((key.clone(), st, made.clone()));
    while k.len() > 1 && (k.len() > MOST || k.iter().filter_map(|x| x.2.as_ref().ok()).map(|l| l.bytes()).sum::<usize>() > KEPT) {
        drop(k.remove(0))
    }
    made.map_err(|e| anyhow!("{e}"))
}
fn bytes(s: &Source) -> Result<Arc<Vec<u8>>> {
    Ok(match s {
        Source::Bytes(b) => b.clone(),
        // (made where it is drawn: no file of it is ever read)
        Source::Made(_) => Arc::default(),
        Source::File(p) => {
            ensure!(std::fs::metadata(p)?.len() <= FILE, "'{}' is too large", p.display());
            Arc::new(pn_base::bounded::read(p, FILE)?)
        }
    })
}
/// A picture at a place of a surface (v upwards), between its points, as it lies there and goes on at its edges.
fn at(p: &Image, t: &read::Tex, uv: [f64; 2]) -> [f64; 4] {
    let (u, v) = (uv[0], 1.0 - uv[1]);
    let place = |r: [f64; 3], wrap: u8| {
        let x = r[0] * u + r[1] * v + r[2];
        match wrap {
            0 => x.rem_euclid(1.0),
            1 => 1.0 - (x.rem_euclid(2.0) - 1.0).abs(),
            _ => x.clamp(0.0, 1.0),
        }
    };
    let (x, y) = (place(t.map[0], t.wrap[0]) * p.w as f64 - 0.5, place(t.map[1], t.wrap[1]) * p.h as f64 - 0.5);
    let point = |i: f64, n: u32, wrap: u8| if wrap == 0 { i.rem_euclid(n as f64) as usize } else { i.clamp(0.0, n as f64 - 1.0) as usize };
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let of = |i: f64, j: f64| p.px[point(y.floor() + j, p.h, t.wrap[1]) * p.w as usize + point(x.floor() + i, p.w, t.wrap[0])];
    let c = [of(0.0, 0.0), of(1.0, 0.0), of(0.0, 1.0), of(1.0, 1.0)];
    std::array::from_fn(|k| {
        let c = c.map(|v| v[k] as f64);
        (c[0] * (1.0 - fx) + c[1] * fx) * (1.0 - fy) + (c[2] * (1.0 - fx) + c[3] * fx) * fy
    })
}
/// Half as large, the mean of four.
fn halved(i: &Image) -> Image {
    let (w, h) = ((i.w / 2).max(1), (i.h / 2).max(1));
    let at = |x: u32, y: u32| i.px[(y.min(i.h - 1) * i.w + x.min(i.w - 1)) as usize];
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let p = [at(x * 2, y * 2), at(x * 2 + 1, y * 2), at(x * 2, y * 2 + 1), at(x * 2 + 1, y * 2 + 1)];
            px.push(std::array::from_fn(|k| p.iter().map(|v| v[k]).sum::<f32>() * 0.25))
        }
    }
    Image { w, h, px, color_space: i.color_space.clone() }
}
impl Loaded {
    /// A picture as numbers as they are stored, or as light of sRGB's primaries.
    pub(crate) fn picture(&self, i: usize, light: bool) -> Option<&Arc<Image>> {
        self.pictures.get(i)?[light as usize]
            .get_or_init(|| {
                if let Source::Made(n) = &self.asset.pictures[i] {
                    return Some(Arc::new(self.made(n)));
                }
                let b = bytes(&self.asset.pictures[i]).ok()?;
                let mut img = pn_media::stored_image(&b, PIXELS).ok()?;
                while img.w.max(img.h) > self.side {
                    img = halved(&img)
                }
                if light {
                    img.px.iter_mut().for_each(|c| (0..3).for_each(|k| c[k] = Transfer::Srgb.decode(c[k] as f64) as f32))
                }
                Some(Arc::new(img))
            })
            .as_ref()
    }
    /// What a network makes of its pictures and of places on the surface, point by point, as large as the largest of them.
    fn made(&self, n: &read::net::Net) -> Image {
        let mut of: HashMap<(usize, bool), Arc<Image>> = HashMap::new();
        n.pictures(&mut |t, light| {
            // (a network is made of files alone)
            if !matches!(self.asset.pictures.get(t.picture), Some(Source::Made(_)))
                && let Some(p) = self.picture(t.picture, light)
            {
                of.insert((t.picture, light), p.clone());
            }
        });
        let most = |f: &dyn Fn(&Image) -> u32| of.values().map(|p| f(p)).max();
        let side = self.side.min(MADE);
        let (w, h) = (most(&|p| p.w).unwrap_or(RAMP).clamp(1, side), most(&|p| p.h).unwrap_or(RAMP).clamp(1, side));
        let sample = |t: &read::Tex, light: bool, uv: [f64; 2]| of.get(&(t.picture, light)).map_or([0.0; 4], |p| at(p, t, uv));
        let mut px = vec![[0f32; 4]; (w * h) as usize];
        let rows = (h as usize).div_ceil(std::thread::available_parallelism().map_or(4, |n| n.get()).min(8)).max(1);
        std::thread::scope(|s| {
            for (k, part) in px.chunks_mut(rows * w as usize).enumerate() {
                let sample = &sample;
                s.spawn(move || {
                    for (i, c) in part.iter_mut().enumerate() {
                        let (x, y) = (i % w as usize, k * rows + i / w as usize);
                        let v = n.at([(x as f64 + 0.5) / w as f64, 1.0 - (y as f64 + 0.5) / h as f64], sample);
                        let a = if v.1 == 4 { v.0[3] } else { 1.0 };
                        *c = [v.0[0] as f32, v.0[1] as f32, v.0[2] as f32, a as f32]
                    }
                });
            }
        });
        Image { w, h, px, color_space: String::new() }
    }
    /// Pictures that cannot be shown.
    pub fn missing(&self) -> usize {
        (0..self.pictures.len()).filter(|i| self.pictures[*i][0].get().is_none_or(Option::is_none) && self.picture(*i, true).is_none()).count()
    }
    /// What is kept of it.
    fn bytes(&self) -> usize {
        let own: usize = self.asset.meshes.iter().map(|m| m.bytes()).sum();
        let pictures: usize = self.pictures.iter().flatten().filter_map(|p| p.get()?.as_ref()).map(|i| i.px.len() * size_of::<[f32; 4]>()).sum();
        own + pictures + self.meshes.lock().values().map(|m| m.bytes()).sum::<usize>()
    }
    /// Triangles of a body of a part at a moment.
    pub(crate) fn mesh(&self, part: usize, body: usize, t: f64, places: &[M34], dots: f64) -> Arc<Mesh> {
        let b = &self.asset.parts[part].bodies[body];
        let g = self.asset.meshes.get(b.mesh);
        let moves = b.skin.is_some() || g.is_some_and(|g| g.moved.len() > 1);
        let mut key = dots.to_bits();
        if moves {
            let m: Vec<u8> = places.iter().flat_map(|m| m.0.as_flattened().iter().flat_map(|v| v.to_bits().to_le_bytes()).collect::<Vec<_>>()).collect();
            key = hash64(&t.to_bits().to_le_bytes(), hash64(&m, key))
        }
        // (a mesh that moves with nothing is one for all of its parts)
        let of = if b.skin.is_some() { (part, body, key) } else { (usize::MAX, b.mesh, key) };
        if let Some(m) = self.meshes.lock().get(&of) {
            return m.clone();
        }
        let m = Arc::new(Mesh::new(self.asset.soup(b, part, t, places, dots)));
        let mut k = self.meshes.lock();
        // (what moves is made for every picture: some are kept)
        if moves && k.len() > 64 + self.asset.meshes.len() {
            k.retain(|x, _| x.2 == dots.to_bits())
        }
        k.entry(of).or_insert(m).clone()
    }
    /// A surface as the kernel has it. `light`: what light of sRGB's primaries is in those of the picture.
    pub(crate) fn surface(&self, i: usize, light: &dyn Fn([f32; 3]) -> [f32; 3], gain: f32, picture: &mut dyn FnMut(Picture) -> i32, key: &str, said: &mut Vec<String>) -> Mat {
        let s = self.asset.surfaces.get(i).cloned().unwrap_or_default();
        let c = light([s.color[0] as f32, s.color[1] as f32, s.color[2] as f32]);
        let mut m = Mat::new(kind::PBR, [c[0], c[1], c[2], s.color[3] as f32]);
        let g = light(s.glow.map(|v| v as f32));
        m.emit = [g[0] * gain, g[1] * gain, g[2] * gain, kind::PBR];
        let f = ((s.ior - 1.0) / (s.ior + 1.0)).powi(2);
        m.a = [s.rough as f32, s.metal as f32, f as f32, s.bump as f32];
        m.b[1] = s.normals as f32;
        let mut cut = s.color[3] < 1.0;
        // pictures lie by maps of their own: two of them a material has
        let mut maps: Vec<[[f64; 3]; 2]> = vec![];
        for (slot, t) in s.pictures.iter().enumerate() {
            let Some(t) = t else { continue };
            let color = matches!(slot, read::COLOR | read::GLOW);
            let Some(img) = self.picture(t.picture, color) else { continue };
            let img = if color { in_light(img, light) } else { img.clone() };
            let name = hash64(format!("{key} {} {color} {:?}", t.picture, light([0.2, 0.3, 0.4]).map(f32::to_bits)).as_bytes(), self.stamp);
            let i = picture(Picture { from: From_::File(img, name), part: [0.0, 0.0, 1.0, 1.0], premultiplied: false });
            if i < 0 {
                continue;
            }
            let mut i = i | (t.channel as i32) << 8 | super::OWN_EDGES | (t.wrap[0].min(2) as i32) << 12 | (t.wrap[1].min(2) as i32) << 14;
            if t.second {
                i |= super::SECOND
            }
            if t.map != [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
                let k = maps.iter().position(|m| *m == t.map).unwrap_or_else(|| {
                    maps.push(t.map);
                    maps.len() - 1
                });
                match k {
                    0 => i |= super::MAP_A,
                    1 => i |= super::MAP_B,
                    _ => said.push(format!("{}: its pictures lie by more than two maps: the first stands for the others", s.name)),
                }
                if k >= 2 {
                    i |= super::MAP_A
                }
            }
            match slot {
                read::COLOR => {
                    m.t0[0] = i;
                    // (whatever its pictures say, it is there: their alpha is not looked at)
                    if s.cut.is_some_and(|c| c < 0.0) {
                        m.c[2] = 1.0
                    } else {
                        cut = true
                    }
                }
                read::ROUGH => m.t0[1] = i,
                read::METAL => m.t0[2] = i,
                read::HEIGHT => m.t0[3] = i,
                read::NORMAL => m.t1[0] = i,
                read::GLOW => m.t1[1] = i,
                _ => {
                    m.t1[2] = i;
                    cut = true
                }
            }
        }
        // (the rows of the maps, where a projection would have its eye)
        let row = |r: [f64; 3]| [r[0] as f32, r[1] as f32, r[2] as f32, 0.0];
        if let Some(a) = maps.first() {
            (m.pj[0], m.pj[1]) = (row(a[0]), row(a[1]))
        }
        if let Some(b) = maps.get(1) {
            (m.pj[2], m.p0) = (row(b[0]), row(b[1]))
        }
        if s.unlit {
            m.emit[3] = kind::PLAIN;
            m.a[0] = gain
        }
        m.c[0] = cut as u8 as f32;
        m.c[1] = 1.0;
        m.c[3] = s.cut.filter(|c| *c > 0.0).unwrap_or(0.0) as f32;
        m.m2[3] = s.one_side as u8 as f32;
        m
    }
}
/// The light of a picture in other primaries.
pub(crate) fn in_light(lit: &Arc<Image>, light: &dyn Fn([f32; 3]) -> [f32; 3]) -> Arc<Image> {
        if light([1.0, 0.0, 0.0]) == [1.0, 0.0, 0.0] {
            return lit.clone();
        }
        // (three columns say all of it)
        let m = [light([1.0, 0.0, 0.0]), light([0.0, 1.0, 0.0]), light([0.0, 0.0, 1.0])];
        static KEPT: Mutex<Vec<(usize, [u32; 9], Arc<Image>, std::sync::Weak<Image>)>> = Mutex::new(vec![]);
        let key: [u32; 9] = std::array::from_fn(|i| m[i / 3][i % 3].to_bits());
        let at = Arc::as_ptr(lit) as usize;
        {
            let mut k = KEPT.lock();
            k.retain(|x| x.3.strong_count() > 0);
            if let Some(x) = k.iter().find(|x| x.0 == at && x.1 == key) {
                return x.2.clone();
            }
        }
        let px = lit.px.iter().map(|c| std::array::from_fn(|i| if i == 3 { c[3] } else { m[0][i] * c[0] + m[1][i] * c[1] + m[2][i] * c[2] })).collect();
        let img = Arc::new(Image { w: lit.w, h: lit.h, px, color_space: String::new() });
        let mut k = KEPT.lock();
        k.push((at, key, img.clone(), Arc::downgrade(lit)));
        while k.len() > 1 && k.iter().map(|x| x.2.px.len() * size_of::<[f32; 4]>()).sum::<usize>() > 2 * PICTURES {
            k.remove(0);
        }
        img
}
/// What a file holds, in words for whoever imports it: parts, triangles, cameras, lights, seconds, sets of variants, what was left out.
pub fn told(path: &Path) -> Result<serde_json::Value> {
    told_chosen(path, "")
}
pub fn told_chosen(path: &Path, chosen: &str) -> Result<serde_json::Value> {
    let l = load_chosen(path, chosen)?;
    let a = &l.asset;
    let tris: usize = a.meshes.iter().map(|m| m.corners.len() / 3).sum();
    let dots: usize = a.meshes.iter().filter(|m| m.dots).map(|m| m.places.len()).sum();
    Ok(serde_json::json!({
        "parts": a.parts.iter().filter(|p| !p.bodies.is_empty()).map(|p| p.name.clone()).take(200).collect::<Vec<_>>(),
        "triangles": tris, "points": dots, "materials": a.surfaces.len(), "pictures": a.pictures.len(), "missing_pictures": l.missing(),
        "cameras": a.parts.iter().filter(|p| p.camera.is_some()).map(|p| p.name.clone()).collect::<Vec<_>>(),
        "lights": a.parts.iter().filter(|p| p.light.is_some()).count(), "seconds": a.length - a.begin, "animated": a.moves(), "notes": a.notes,
        "variants": variants(a),
    }))
}
/// Sets of variants, what they may be and what is chosen.
pub fn variants(a: &Asset) -> serde_json::Value {
    serde_json::Value::Array(a.variants.iter().take(200).map(|v| serde_json::json!({"prim": v.prim, "set": v.set, "choices": v.choices, "chosen": v.chosen})).collect())
}
