//! Title caches: layouts, glyph coverage masks (with reductions for blurred text) and finished frames.
use super::layout::{CellId, Spec, TextLayout, Wrap};
use super::runs::Runs;
use crate::text_ffi::{GlyphStyle, Mask, raster_glyph};
use crate::*;

pub(super) struct Lru<V> {
    map: HashMap<u64, (V, u64, u64)>,
    tick: u64,
    bytes: u64,
    cap: u64,
}
impl<V: Clone> Lru<V> {
    fn new(cap: u64) -> Self {
        Lru { map: HashMap::new(), tick: 0, bytes: 0, cap }
    }
    pub fn get(&mut self, k: u64) -> Option<V> {
        self.tick += 1;
        let e = self.map.get_mut(&k)?;
        e.1 = self.tick;
        Some(e.0.clone())
    }
    pub fn put(&mut self, k: u64, v: V, bytes: u64) {
        self.tick += 1;
        if let Some(o) = self.map.insert(k, (v, self.tick, bytes)) {
            self.bytes -= o.2;
        }
        self.bytes += bytes;
        while self.bytes > self.cap && self.map.len() > 1 {
            let Some(old) = self.map.iter().min_by_key(|e| e.1.1).map(|e| *e.0) else { break };
            if let Some(o) = self.map.remove(&old) {
                self.bytes -= o.2;
            }
        }
    }
    fn clear(&mut self) {
        self.map.clear();
        self.bytes = 0;
    }
}
pub(super) struct Caches {
    /// By text and style without the wrap width.
    wraps: Lru<Arc<Wrap>>,
    /// By text, style and line breaks.
    layouts: Lru<Arc<TextLayout>>,
    rasters: Lru<Arc<Raster>>,
    /// Finished frames of titles at rest, and titles that were drawn once: a frame is kept when it is asked for again, so that keyframed titles
    /// (a new picture in every frame) neither fill the cache nor hold a full-size texture each.
    pub still: Lru<(super::draw::Drawn, Option<Fence>)>,
    pub once: Lru<()>,
    /// Whether a text has the same letterforms at two sizes.
    pub optical: Lru<bool>,
    /// How much smaller a text is in its frame.
    pub fitted: Lru<f32>,
    /// Titles that have been made ahead of time.
    prepared: Lru<()>,
    /// Runs of characters, by the text and how they are written.
    runs: Lru<Arc<Runs>>,
    /// Gradients, by their stops and encoding.
    pub ramps: Lru<Tex>,
}
pub(super) fn caches() -> &'static Mutex<Caches> {
    static C: OnceLock<Mutex<Caches>> = OnceLock::new();
    C.get_or_init(|| {
        Mutex::new(Caches {
            wraps: Lru::new(512),
            layouts: Lru::new(512),
            rasters: Lru::new(384 << 20),
            still: Lru::new(400 << 20),
            once: Lru::new(256),
            optical: Lru::new(256),
            fitted: Lru::new(256),
            prepared: Lru::new(256),
            runs: Lru::new(256),
            ramps: Lru::new(64),
        })
    })
}
/// Drop every cached layout, mask and frame (memory pressure, project close).
pub fn purge() {
    let mut c = caches().lock();
    c.wraps.clear();
    c.layouts.clear();
    c.rasters.clear();
    c.still.clear();
    c.once.clear();
    c.optical.clear();
    c.prepared.clear();
    c.runs.clear();
    c.ramps.clear();
}
/// Runs of a text that travel with its parameters (`titles::RUNS`).
pub(super) fn runs_of(text: &str, json: &str) -> Arc<Runs> {
    if json.is_empty() {
        static NONE: OnceLock<Arc<Runs>> = OnceLock::new();
        return NONE.get_or_init(Default::default).clone();
    }
    let key = hash64(json.as_bytes(), hash64(text.as_bytes(), 3));
    if let Some(r) = caches().lock().runs.get(key) {
        return r;
    }
    let r = Arc::new(super::runs::of(text, &serde_json::from_str::<Vec<TextRun>>(json).unwrap_or_default()));
    caches().lock().runs.put(key, r.clone(), 1);
    r
}
/// Whether a title has not been made ahead of time yet; it counts as made from now on.
pub(super) fn first_time(key: u64) -> bool {
    let mut c = caches().lock();
    let first = c.prepared.get(key).is_none();
    if first {
        c.prepared.put(key, (), 1);
    }
    first
}
pub(super) fn layout_of(spec: &Spec) -> Arc<TextLayout> {
    let base = spec.key_at_any_width();
    // filled lines depend on the width itself
    let filled = if spec.fills() { spec.max_width.to_bits() as u64 + 1 } else { 0 };
    let key = |w: &Wrap| hash64(&[w.key(spec.max_width).to_le_bytes(), filled.to_le_bytes()].concat(), base);
    // one that never breaks says nothing about where one of a width does
    let free = !spec.max_width.is_finite();
    let unbroken = hash64(&[2], base);
    if let Some(l) = free.then(|| caches().lock().layouts.get(unbroken)).flatten() {
        return l;
    }
    let wrap = caches().lock().wraps.get(base).filter(|_| !free);
    if let Some(w) = wrap
        && let Some(l) = caches().lock().layouts.get(key(&w))
    {
        return l;
    }
    let _p = perf::scope("titles.layout");
    let l = Arc::new(TextLayout::build(spec));
    if l.missing_font {
        static SEEN: Mutex<Vec<String>> = Mutex::new(vec![]);
        let mut seen = SEEN.lock();
        if !seen.contains(&spec.font) {
            logw!("titles", "font '{}' is not installed; using the system font", spec.font);
            seen.push(spec.font.clone());
        }
    }
    for f in l.fallback.iter().filter(|f| f.font.is_none()) {
        logw!("titles", "no installed font has {}", f.text);
    }
    let k = if free { unbroken } else { key(&l.wrap) };
    let mut c = caches().lock();
    if !free {
        c.wraps.put(base, l.wrap.clone(), 1);
    }
    c.layouts.put(k, l.clone(), 1);
    l
}

// ------------------------------------------------------------------ glyph masks
/// Reductions by 2 kept for blurred text.
pub(super) const LEVELS: usize = 7;
/// Empty texels around every packed level.
pub(super) const BORDER: u32 = 1;
#[derive(Copy, Clone, Default)]
pub(super) struct Slot {
    pub page: u16,
    pub at: [[u16; 2]; LEVELS],
    pub size: [[u16; 2]; LEVELS],
}
pub(super) struct Cell {
    /// Placement of the mask relative to the glyph origin, in texels.
    pub left: f32,
    pub top: f32,
    pub w: u32,
    pub h: u32,
    pub mask: Slot,
    pub color: Option<Slot>,
}
pub(super) struct Raster {
    /// Texels per point.
    pub scale: f32,
    pub levels: usize,
    /// Number of strokes in the masks.
    pub strokes: usize,
    pub cells: Vec<Option<Cell>>,
    /// Texels are pixels: cell of every glyph of the layout, and the pixel its origin lies in.
    pub exact: Option<Vec<(u32, [f32; 2])>>,
    pub masks: Vec<Tex>,
    pub colors: Vec<Tex>,
}
/// A mask to be made.
pub(super) struct Want {
    pub id: CellId,
    pub phase: [f32; 2],
}
/// Shelf packing: (page, x, y) per rectangle and page sizes.
fn pack(sizes: &[(u32, u32)]) -> (Vec<(u16, u16, u16)>, Vec<(u32, u32)>) {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse((sizes[i].1, sizes[i].0)));
    let area: u64 = sizes.iter().map(|s| s.0 as u64 * s.1 as u64).sum();
    let widest = sizes.iter().map(|s| s.0).max().unwrap_or(1);
    let pw = (((area as f64 * 1.15).sqrt() as u32).next_power_of_two()).clamp(256, 4096).max(widest);
    const PH: u32 = 8192;
    let mut out = vec![(0u16, 0u16, 0u16); sizes.len()];
    let mut pages: Vec<(u32, u32)> = vec![];
    let (mut x, mut y, mut sh) = (pw, 0, 0);
    for i in order {
        let (w, h) = sizes[i];
        if pages.is_empty() || x + w > pw {
            let ny = if pages.is_empty() { 0 } else { y + sh };
            if pages.is_empty() || ny + h > PH.max(h) {
                pages.push((pw, 0));
                y = 0;
            } else {
                y = ny;
            }
            (x, sh) = (0, h);
        }
        out[i] = (pages.len() as u16 - 1, x as u16, y as u16);
        x += w;
        let p = pages.last_mut().unwrap();
        p.1 = p.1.max(y + h);
    }
    (out, pages)
}
/// Half-size copy through the binomial kernel 1-3-3-1; texels outside count as zero, so the copy grows by one texel on every side.
fn halve(src: &[u8], w: u32, h: u32, n: usize) -> (Vec<u8>, u32, u32) {
    let (w, h) = (w as usize, h as usize);
    let (dw, dh) = (w.div_ceil(2) + 2, h.div_ceil(2) + 2);
    const K: [u32; 4] = [1, 3, 3, 1];
    // rows first: one output row per input row, then columns
    let mut tmp = vec![0u16; dw * h * n];
    for y in 0..h {
        for x in 0..dw {
            for c in 0..n {
                let mut s = 0;
                for (k, g) in K.iter().enumerate() {
                    let i = 2 * x as isize - 3 + k as isize;
                    if (0..w as isize).contains(&i) {
                        s += g * src[(y * w + i as usize) * n + c] as u32;
                    }
                }
                tmp[(y * dw + x) * n + c] = s as u16;
            }
        }
    }
    let mut out = vec![0u8; dw * dh * n];
    let mut acc = vec![0u32; dw * n];
    for y in 0..dh {
        acc.fill(32);
        for (k, g) in K.iter().enumerate() {
            let i = 2 * y as isize - 3 + k as isize;
            if (0..h as isize).contains(&i) {
                for (a, t) in acc.iter_mut().zip(&tmp[i as usize * dw * n..]) {
                    *a += g * *t as u32;
                }
            }
        }
        for (o, a) in out[y * dw * n..].iter_mut().zip(&acc) {
            *o = (a / 64) as u8;
        }
    }
    (out, dw as u32, dh as u32)
}
/// Texel of a reduction that sits at base texel 0 (each reduction shifts by one of its own texels).
pub(super) fn reduction_origin(level: usize) -> f32 {
    2.0 * (1.0 - 0.5f32.powi(level as i32))
}
impl Raster {
    fn build(lay: &TextLayout, want: &[Want], scale: f32, strokes: [f32; 3], levels: usize, samples: u32) -> Raster {
        let _p = perf::scope("titles.raster");
        let n = want.len();
        // every glyph independently, on a few threads
        let next = std::sync::atomic::AtomicUsize::new(0);
        let slots: Vec<Mutex<Option<Mask>>> = (0..n).map(|_| Mutex::new(None)).collect();
        let work = || loop {
            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if i >= n {
                break;
            }
            let Want { id, phase } = &want[i];
            let u = &lay.faces[id.face as usize];
            let st = GlyphStyle { scale, skew: u.skew, bold: u.bold, strokes, pad: 2, turn: id.turn, phase: *phase, samples };
            *slots[i].lock() = match &u.picture {
                Some((p, em, _)) => p.mask(*em, &st),
                None => raster_glyph(&u.face, id.gid, &st),
            };
        };
        let threads = std::thread::available_parallelism().map(|p| p.get()).unwrap_or(4).min(8).min(n.div_ceil(3));
        if threads <= 1 {
            work();
        } else {
            std::thread::scope(|s| {
                for _ in 0..threads {
                    s.spawn(work);
                }
            });
        }
        let masks: Vec<Option<Mask>> = slots.into_iter().map(|s| s.into_inner()).collect();
        let n_strokes = strokes.iter().take_while(|s| **s > 0.0).count();
        let chans = [1, 2, 4, 4][n_strokes];
        // interleave fill/outer, build reductions, pack
        struct Img {
            cell: usize,
            level: usize,
            color: bool,
            w: u32,
            h: u32,
            px: Vec<u8>,
        }
        let mut imgs: Vec<Img> = vec![];
        for (i, m) in masks.iter().enumerate() {
            let Some(m) = m else { continue };
            // fill, then the glyph grown by one stroke after the other
            let base: Vec<u8> = match chans {
                1 => m.fill.clone(),
                _ => (0..m.fill.len())
                    .flat_map(|i| {
                        let mut last = m.fill[i];
                        (0..chans).map(move |c| {
                            if c > 0 {
                                last = last.max(m.outer[(c - 1).min(n_strokes - 1)][i])
                            }
                            last
                        })
                    })
                    .collect(),
            };
            for color in [false, true] {
                if color && m.rgba.is_empty() {
                    continue;
                }
                let c = if color { 4 } else { chans };
                let (mut px, mut w, mut h) = (if color { m.rgba.clone() } else { base.clone() }, m.w, m.h);
                for level in 0..levels {
                    let nx = if level + 1 < levels { Some(halve(&px, w, h, c)) } else { None };
                    imgs.push(Img { cell: i, level, color, w, h, px });
                    let Some(nx) = nx else { break };
                    (px, w, h) = nx;
                }
            }
        }
        let mut cells: Vec<Option<Cell>> = masks
            .iter()
            .map(|m| {
                m.as_ref().map(|m| Cell { left: m.left as f32, top: m.top as f32, w: m.w, h: m.h, mask: Slot::default(), color: None })
            })
            .collect();
        let mut tex = [vec![], vec![]];
        for color in [false, true] {
            let list: Vec<&Img> = imgs.iter().filter(|i| i.color == color).collect();
            if list.is_empty() {
                continue;
            }
            let bpp = if color { 4 } else { chans };
            let (at, pages) = pack(&list.iter().map(|i| (i.w + 2 * BORDER, i.h + 2 * BORDER)).collect::<Vec<_>>());
            let mut data: Vec<Vec<u8>> = pages.iter().map(|p| vec![0u8; (p.0 * p.1) as usize * bpp]).collect();
            for (im, (pg, x, y)) in list.iter().zip(&at) {
                let (pw, d) = (pages[*pg as usize].0 as usize, &mut data[*pg as usize]);
                let n = im.w as usize * bpp;
                for r in 0..im.h as usize {
                    let o = ((*y as usize + BORDER as usize + r) * pw + *x as usize + BORDER as usize) * bpp;
                    d[o..o + n].copy_from_slice(&im.px[r * n..r * n + n]);
                }
                let c = cells[im.cell].as_mut().unwrap();
                let slot = if color { c.color.get_or_insert_with(Slot::default) } else { &mut c.mask };
                slot.page = *pg;
                slot.at[im.level] = [*x, *y];
                slot.size[im.level] = [im.w as u16, im.h as u16];
            }
            let f = if color || chans == 4 {
                fmt::RGBA8
            } else if chans == 2 {
                fmt::RG8
            } else {
                fmt::R8
            };
            tex[color as usize] = pages.iter().zip(&data).map(|(p, d)| gpu().main.texture_from(p.0, p.1, f, d)).collect();
        }
        let [masks, colors] = tex;
        Raster { scale, levels, strokes: n_strokes, cells, exact: None, masks, colors }
    }
    fn bytes(&self) -> u64 {
        self.masks.iter().chain(&self.colors).map(|t| t.width() as u64 * t.height() as u64 * bytes_per_pixel(t.format()) as u64).sum()
    }
}
/// Masks for a layout: scales are quantized so that viewer resizes and animated sizes reuse them.
pub(super) fn raster_of(lay: &TextLayout, px_per_unit: f32, em: f32, strokes: [f32; 3], blurred: bool) -> Arc<Raster> {
    let want = px_per_unit * 2.0;
    let q = 2f32.powf((want.max(1e-3).log2() * 2.0 - 1e-3).ceil() * 0.5);
    let scale = q.min(3000.0 / em.max(1.0)).max(0.02);
    let levels = if blurred { LEVELS } else { 1 };
    let k = hash64(bytemuck::cast_slice(&[scale, strokes[0], strokes[1], strokes[2], levels as f32]), lay.cells_key);
    if let Some(r) = caches().lock().rasters.get(k) {
        return r;
    }
    let want: Vec<Want> = lay.cells.iter().map(|id| Want { id: *id, phase: [0.0; 2] }).collect();
    let r = Arc::new(Raster::build(lay, &want, scale, strokes, levels, 1));
    caches().lock().rasters.put(k, r.clone(), r.bytes().max(1));
    r
}
/// Steps of the place of a glyph in its pixel: finer than what a mask of 8 bits can tell.
const PHASES: f32 = 512.0;
/// Masks whose texels are the pixels of the frame, for glyphs that stand still: what CoreText draws at that place, to the last bit of the mask.
/// `at`: places of the origins of the layout's glyphs in pixels.
pub(super) fn exact_of(lay: &TextLayout, at: &[[f32; 2]], px_per_unit: f32, strokes: [f32; 3]) -> Arc<Raster> {
    let mut ids: HashMap<(CellId, u32, u32), u32> = HashMap::new();
    let mut want: Vec<Want> = vec![];
    let mut of = Vec::with_capacity(at.len());
    let mut h = hash64(bytemuck::cast_slice(&[px_per_unit, strokes[0], strokes[1], strokes[2]]), lay.cells_key ^ 0x45);
    for (g, p) in lay.glyphs.iter().zip(at) {
        let q = p.map(|v| (v * PHASES).round());
        let cell = q.map(|v| (v / PHASES).floor());
        let f = [0, 1].map(|k| (q[k] - cell[k] * PHASES) as u32);
        let id = lay.cells[g.cell as usize];
        let n = *ids.entry((id, f[0], f[1])).or_insert_with(|| {
            want.push(Want { id, phase: f.map(|v| v as f32 / PHASES) });
            want.len() as u32 - 1
        });
        // (which glyph it is as well: where every one has a phase of its own, `n` only counts them)
        h = hash64(bytemuck::cast_slice(&[n, g.cell, f[0], f[1], cell[0].to_bits(), cell[1].to_bits()]), h);
        of.push((n, cell));
    }
    if let Some(r) = caches().lock().rasters.get(h) {
        return r;
    }
    let r = Arc::new(Raster { exact: Some(of), ..Raster::build(lay, &want, px_per_unit, strokes, 1, 4) });
    caches().lock().rasters.put(h, r.clone(), r.bytes().max(1));
    r
}
