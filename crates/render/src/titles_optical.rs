//! Keyframed sizes of fonts whose letterforms depend on the size (optical sizes, size-specific tracking: the system font, New York). A layout and
//! its masks are made for steps of size; between two of them every letter moves in a straight line from one place to the other and has the shape
//! of the nearer one. The first frame that is drawn has the others made meanwhile. The keys are steps too, so at a key a title is exactly what a
//! still title of that size is. Other fonts have the same shape at every size and keep the one layout of their largest key.
use super::layout::{Line, TextLayout};
use super::raster::{caches, first_time, layout_of};
use super::*;

/// Steps per doubling of the size.
const STEPS: f32 = 4.0;

/// The layout a style is drawn with; sizes of the style become relative to it. `out`: the frame it is drawn into, if it is.
pub(super) fn layout(st: &mut Style, out: Option<(u32, u32)>) -> Arc<TextLayout> {
    let base = st.spec.size;
    let size = (base * st.zoom).max(0.1);
    if st.sizes.is_empty() || alike(st, base * st.least) {
        return layout_of(&st.spec);
    }
    if let Some(o) = out {
        prepare(st, o)
    }
    let (lo, hi) = steps(&st.sizes, size);
    // large letters have the shape of the largest ones: they need no masks of their own
    if alike(st, lo) {
        return layout_of(&st.spec);
    }
    let t = if hi > lo * 1.0001 { (size / lo).ln() / (hi / lo).ln() } else { 0.0 };
    let near = if t < 0.5 { lo } else { hi };
    let at = |l: f32| layout_of(&spec_at(st, l));
    let (a, b) = (at(lo), at(hi));
    let lay = if t <= 0.0 || t >= 1.0 || Arc::ptr_eq(&a, &b) {
        at(near)
    } else {
        // lines that break in other places have nothing in common
        between((&a, lo), (&b, hi), t, near).map(Arc::new).unwrap_or_else(|| at(near))
    };
    *st = Style { zoom: size / near, ..at_step(st, near) };
    lay
}
/// The largest size, the one that is set at most, at which the text fits into its frame; lines break as they do at that size. Strokes and padding stay as they
/// are. Found once for a text, its look and its frame.
pub(super) fn shrink(st: &mut Style, w: u32, h: u32) {
    let Some([fw, fh]) = st.frame else { return };
    let of = [fw, fh, st.zoom, px_per_pt(w, h), st.line.map_or(0.0, |l| l.1), st.anchor[0]];
    let key = hash64(bytemuck::cast_slice(&of), st.spec.key());
    let known = caches().lock().fitted.get(key);
    let k = known.unwrap_or_else(|| {
        let fits = |k: f32| {
            let s = Style { spec: Spec { size: st.spec.size * k, ..st.spec.clone() }, ..st.clone() };
            let lay = layout_of(&s.spec);
            if lay.lines.is_empty() {
                return true;
            }
            let p = Placed::new(&s, &lay, w, h, None);
            // (a word that is wider than the frame is no line that could break)
            p.tw <= fw + 0.5 && p.th <= fh + 0.5
        };
        let k = if fits(1.0) {
            1.0
        } else {
            let (mut lo, mut hi) = (0.02f32, 1.0);
            for _ in 0..12 {
                let mid = (lo * hi).sqrt();
                if fits(mid) { lo = mid } else { hi = mid }
            }
            lo
        };
        caches().lock().fitted.put(key, k, 1);
        k
    });
    if k < 1.0 {
        st.spec.size *= k;
        st.sizes.iter_mut().for_each(|s| *s *= k)
    }
}
/// A style drawn at a step of its sizes.
fn at_step(st: &Style, size: f32) -> Style {
    let k = size / st.spec.size;
    let strokes = st.strokes.map(|(w, c)| (w * k, c));
    Style { zoom: 1.0, least: 1.0, strokes, spec: spec_at(st, size), ..st.clone() }
}
/// Layouts and masks of all steps, on another thread, once: making them costs a few milliseconds each.
fn prepare(st: &Style, (w, h): (u32, u32)) {
    // the width that lines are wrapped at does not follow the size: at each step it is this many units
    let width = st.spec.max_width * st.zoom;
    let of = [w as f32, h as f32, st.reach(), st.least, (st.a_in.blurs() || st.a_out.blurs()) as u32 as f32, width];
    if !first_time(hash64(bytemuck::cast_slice(&of), st.spec.key_at_any_width())) {
        return;
    }
    let st = Style { spec: Spec { max_width: width, ..st.spec.clone() }, ..st.clone() };
    sys::spawn("titles.steps", sys::Qos::UserInitiated, move || {
        autorelease(|| {
            let _p = perf::scope("titles.steps");
            let (mut size, top) = (st.spec.size * st.least, st.spec.size);
            loop {
                let mut s = at_step(&st, size);
                s.spec.max_width = width;
                masks(&s, &layout_of(&s.spec), w, h);
                if size >= top * 0.9999 {
                    break;
                }
                if alike(&st, size) {
                    // the larger ones are drawn with the letters of the largest
                    masks(&st, &layout_of(&st.spec), w, h);
                    break;
                }
                size = steps(&st.sizes, size * 1.001).1;
            }
        })
    });
}
/// The same text at another size, wrapped at the width it has at the size that is shown.
fn spec_at(st: &Style, size: f32) -> Spec {
    Spec { size, max_width: st.spec.max_width * size / st.spec.size, ..st.spec.clone() }
}
/// Steps on both sides of a size; the largest key is the largest step.
fn steps(keys: &[f32], size: f32) -> (f32, f32) {
    let n = (size.log2() * STEPS).floor();
    let (mut lo, mut hi) = (2f32.powf(n / STEPS), 2f32.powf((n + 1.0) / STEPS));
    for k in keys {
        if *k <= size * 1.0001 {
            lo = lo.max(*k)
        }
        if *k >= size * 0.9999 {
            hi = hi.min(*k)
        }
    }
    (lo.min(hi), hi)
}
/// Whether a text has the letterforms of its largest size at this one too.
fn alike(st: &Style, size: f32) -> bool {
    let free = Spec { max_width: f32::INFINITY, ..st.spec.clone() };
    let key = hash64(&size.to_bits().to_le_bytes(), free.key());
    if let Some(o) = caches().lock().optical.get(key) {
        return o;
    }
    let (a, b) = (layout_of(&free), layout_of(&Spec { size, ..free.clone() }));
    let (ka, kb) = (1.0 / free.size, 1.0 / size);
    let alike = same_glyphs(&a, &b)
        && a.glyphs.iter().zip(&b.glyphs).all(|(x, y)| (x.x * ka - y.x * kb).abs() < 1e-3 && (x.y * ka - y.y * kb).abs() < 1e-3);
    caches().lock().optical.put(key, alike, 1);
    alike
}
fn same_glyphs(a: &TextLayout, b: &TextLayout) -> bool {
    a.cells == b.cells
        && a.faces.len() == b.faces.len()
        && a.glyphs.len() == b.glyphs.len()
        && a.chars.len() == b.chars.len()
        && a.words.len() == b.words.len()
        && a.lines.len() == b.lines.len()
        && a.lines.iter().zip(&b.lines).all(|(x, y)| x.src == y.src && x.chars == y.chars)
        && a.glyphs.iter().zip(&b.glyphs).all(|(x, y)| x.cell == y.cell)
}
/// Places between two layouts of sizes `a.1` and `b.1`, in units of `near`, one of the two, whose shapes it has.
fn between(a: (&TextLayout, f32), b: (&TextLayout, f32), t: f32, near: f32) -> Option<TextLayout> {
    if !same_glyphs(a.0, b.0) {
        return None;
    }
    let (ka, kb) = ((1.0 - t) * near / a.1, t * near / b.1);
    let mix = |x: f32, y: f32| x * ka + y * kb;
    let mut o = if near == a.1 { a.0 } else { b.0 }.clone();
    let (p, q) = (a.0, b.0);
    for (o, (x, y)) in o.glyphs.iter_mut().zip(p.glyphs.iter().zip(&q.glyphs)) {
        (o.x, o.y) = (mix(x.x, y.x), mix(x.y, y.y))
    }
    for (o, (x, y)) in o.chars.iter_mut().zip(p.chars.iter().zip(&q.chars)) {
        (o.x0, o.x1) = (mix(x.x0, y.x0), mix(x.x1, y.x1))
    }
    for (o, (x, y)) in o.words.iter_mut().zip(p.words.iter().zip(&q.words)) {
        (o.x0, o.x1) = (mix(x.x0, y.x0), mix(x.x1, y.x1))
    }
    for (o, (x, y)) in o.lines.iter_mut().zip(p.lines.iter().zip(&q.lines)) {
        *o = Line {
            x0: mix(x.x0, y.x0),
            x1: mix(x.x1, y.x1),
            baseline: mix(x.baseline, y.baseline),
            size: mix(x.size, y.size),
            mid: mix(x.mid, y.mid),
            ..o.clone()
        }
    }
    (o.w, o.h) = (mix(p.w, q.w), mix(p.h, q.h));
    Some(o)
}
