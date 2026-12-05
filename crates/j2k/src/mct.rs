//! The inverse component transforms of Part 1 (T.800 Annex G): reversible (RCT) and irreversible (ICT). The forward ones are in `fwd`.
use rayon::prelude::*;

/// G-6, G-7 and G-8.
pub fn inv_rct(y: &mut [i32], u: &mut [i32], v: &mut [i32]) {
    y.par_chunks_mut(4096).zip(u.par_chunks_mut(4096).zip(v.par_chunks_mut(4096))).for_each(|(y, (u, v))| {
        for ((y, u), v) in y.iter_mut().zip(u.iter_mut()).zip(v.iter_mut()) {
            let g = *y - ((*u + *v) >> 2);
            let (r, b) = (*v + g, *u + g);
            (*y, *u, *v) = (r, g, b);
        }
    });
}
/// G-12 to G-14.
pub fn inv_ict(y: &mut [f32], cb: &mut [f32], cr: &mut [f32]) {
    y.par_chunks_mut(4096).zip(cb.par_chunks_mut(4096).zip(cr.par_chunks_mut(4096))).for_each(|(y, (cb, cr))| {
        for ((y, cb), cr) in y.iter_mut().zip(cb.iter_mut()).zip(cr.iter_mut()) {
            let (l, b, r) = (*y, *cb, *cr);
            *y = l + 1.402 * r;
            *cb = l - 0.344_13 * b - 0.714_14 * r;
            *cr = l + 1.772 * b;
        }
    });
}
