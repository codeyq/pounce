//! A photo with twice as many pixels each way: a DNG beside it, at the head of their set, as merging makes one (`merge.rs`).
use super::merge::{self, Made, Plan1};
use super::*;
use pn_model::Develop;
use std::path::Path;

/// What a picture on the GPU can have on a side.
const MOST: usize = 16384;
pub(super) fn enlarge(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.begun();
    let list = photos(&p0, a)?;
    ensure!(!list.is_empty(), "there is no photo in it");
    for x in &list {
        let m = merge::item(&p0, x)?;
        let v = m.info.video.first().context("the photo has no size")?;
        ensure!(v.width.max(v.height) as usize * 2 <= MOST, "'{}' has {} x {} pixels: twice as many are more than the {MOST} that a photo can have on a side", m.name, v.width, v.height)
    }
    let plans: Vec<Plan1> = list.iter().map(|x| Plan1::larger(x.clone())).collect();
    merge::each(app, c, a, &p0, &plans, "Enlarge", &|f, done| {
        let m = merge::item(&p0, &f.photos[0])?;
        // (as sharp as the photo is seen: the network learned from pictures that are sharp from pixel to pixel, and makes nothing of what a sensor and a lens have blurred)
        let d = Develop { sharpness: m.decode.raw.sharpness, noise: m.decode.raw.noise, lens: m.decode.raw.lens, ..Default::default() };
        let l = merge::turned(pn_media::light(Path::new(&m.path), &d).with_context(|| format!("'{}'", m.name))?, m.decode.turn);
        let light = pn_vision::enlarge::enlarge(&l, &|x| { done(x, &m.name); !(c.cancelled)() })?;
        let preview = merge::shown(&light, &m, &l);
        Ok(Made { light, of: 0, told: json!({"from": [l.w, l.h]}), preview })
    })
}
