//! A photo of camera RAW without its noise: a DNG beside it, at the head of their set, as merging makes one (`merge.rs`).
use super::merge::{self, Made, Plan1};
use super::*;
use pn_vision::{clean, merge::stack::Noise};

/// What the RAW engine does by itself is about this.
const CRISP: f32 = 1.0;
pub(super) fn denoise(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.begun();
    let list = photos(&p0, a)?;
    let amount = a.f64("amount").unwrap_or(85.0);
    ensure!((0.0..=100.0).contains(&amount), "amount {amount} is outside of 0..100");
    ensure!(!list.is_empty(), "there is no photo in it");
    let mut plans = vec![];
    for x in &list {
        let m = merge::item(&p0, x)?;
        ensure!(m.is_raw_photo(), "'{}' is no camera RAW: its noise was taken away, or changed, when it was made", m.name);
        ensure!(!merge::made(&m), "'{}' was made of others already: take the noise of those", m.name);
        plans.push(Plan1::of_one(x.clone()))
    }
    merge::each(app, c, a, &p0, &plans, "Reduce noise", &|f, done| {
        let m = merge::item(&p0, &f.photos[0])?;
        let l = merge::bare(&m)?;
        let n = Noise::of(&l);
        let mut light = clean::clean(&l, n.shot, n.read, amount as f32 / 100.0, &|x| { done(x, &m.name); !(c.cancelled)() })?;
        // (the others are sharpened as they are developed)
        clean::crisp(&mut light, m.decode.raw.sharpness.map_or(CRISP, |s| s as f32 / 100.0 * CRISP * 1.2));
        let preview = merge::shown(&light, &m, &l);
        Ok(Made { light, of: 0, told: json!({"noise_at_grey": round((n.var(0.18).sqrt() / 0.18 * 100.0) as f64, 2)}), preview })
    })
}
