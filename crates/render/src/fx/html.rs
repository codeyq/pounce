//! HTML graphics (OGraf templates) as generators: the helper `pounce-web` draws the page at the timeline's size (its CSS pixels) and the output's
//! resolution, from the fields at this moment, the clip's actions and the time since its start; the picture comes back with alpha (`pn_media::web`).
//! What cannot be drawn shows nothing there and says why; what is delivered does not go without it (`undrawn`).
use super::*;
use pn_media::web;

pub(super) fn generated(c: &mut Ctx, l: &Layer, info: &mut RenderInfo) -> Result<Tex> {
    match drawn(c, l) {
        Ok(t) => Ok(t),
        Err(e) => {
            let words = format!("{}: {e:#}", l.clip.name);
            info.undrawn.push(words.clone());
            info.warn("html", words);
            solid(c, [0.0; 4])
        }
    }
}
fn drawn(c: &mut Ctx, l: &Layer) -> Result<Tex> {
    let t = web::installed(&l.clip.generator)?;
    let s = t.register();
    let p = P::new(s, &l.clip.gen_params, l.local_t);
    let set = &l.clip.gen_params;
    let data = t.data(|f| f.json(p.v(&f.id), (f.ty == ParamType::Str).then(|| set.text(&f.id))));
    // (of all that the clip is a part of, as titles and generators count: the span is part of the identity of its pictures)
    let (from, long) = l.clip.life_run();
    let schedule = t.schedule(set.text(web::ograf::ACTIONS), long.secs() * 1000.0)?;
    let (w, h) = c.size();
    let since = (l.seq_t - from).secs() * 1000.0;
    let rate = c.env.plan.seq.rate.fps();
    let px = web::frame(&t, &web::Ask { data, schedule, t: since.max(0.0), size: [w, h], zoom: c.k as f64, rate })?;
    let made = c.env.q.texture_from(w, h, pn_gpu::fmt::RGBA8, &px);
    // (premultiplied code values, as every generator's)
    c.pass(&UTIL, "ut_scale").ins(&[&made]).u(&[[1.0, 0.0, 0.0, 0.0]]).at(w, h, fmt::RGBA16F)
}
