//! `fx` op=sample: the colour of the screen as a chroma key sees it: before the key, in the light the key works in, whatever is shown on a display.
use super::*;
use pn_color::Transfer;
use pn_engine::Engine;
use pn_media::Image;

/// A screen is at least this share of the edges of the frame.
const SHARE: f64 = 0.05;
/// How much stronger green or blue is than the two others, in light.
const PURE: f64 = 1.4;
/// Half side of what is taken around one place, of the height.
const AROUND: f64 = 0.012;

type Rgb = [f64; 3];
fn median(mut v: Vec<Rgb>) -> Rgb {
    let n = v.len() / 2;
    [0, 1, 2].map(|k| {
        v.select_nth_unstable_by(n, |a, b| a[k].total_cmp(&b[k]));
        v[n][k]
    })
}
/// Points of a field of the frame (0..1), in light; what is transparent is none.
fn field(i: &Image, light: &dyn Fn([f32; 4]) -> Rgb, x: [f64; 2], y: [f64; 2]) -> Vec<Rgb> {
    let at = |v: f64, n: u32| ((v * n as f64).floor().max(0.0) as u32).min(n - 1);
    let mut out = vec![];
    for j in at(y[0], i.h)..=at(y[1], i.h) {
        for k in at(x[0], i.w)..=at(x[1], i.w) {
            let p = i.px[(j * i.w + k) as usize];
            if p[3] > 0.5 {
                out.push(light(p))
            }
        }
    }
    out
}
/// The green or blue along the edges of the frame, whichever is more.
fn screen(i: &Image, light: &dyn Fn([f32; 4]) -> Rgb) -> Option<Rgb> {
    let edge = 0.08;
    let sides = [([0.0, edge], [0.0, 1.0]), ([1.0 - edge, 1.0], [0.0, 1.0]), ([0.0, 1.0], [0.0, edge])];
    let all: Vec<Rgb> = sides.iter().flat_map(|(x, y)| field(i, light, *x, *y)).collect();
    let of = |k: usize| -> Vec<Rgb> { all.iter().copied().filter(|p| p[k] > 0.004 && (0..3).all(|o| o == k || p[k] > PURE * p[o])).collect() };
    let best = [of(1), of(2)].into_iter().max_by_key(Vec::len)?;
    (best.len() as f64 > SHARE * all.len().max(1) as f64).then(|| median(best))
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let names: Vec<String> = a.str("fx").map(str::to_string).into_iter().chain(a.strings("fxs")).collect();
    ensure!(!names.is_empty(), "fx is required (fx:88)");
    let pts: Vec<[f64; 2]> = a.list("points").iter().map(|p| p.as_array().and_then(|v| Some([v.first()?.as_f64()?, v.get(1)?.as_f64()?]))).collect::<Option<_>>().context("points: each is [x, y]")?;
    ensure!(pts.len() < 3 && pts.iter().flatten().all(|v| (0.0..=1.0).contains(v)), "points: one place or two corners, [x, y] from 0 to 1 of the frame");
    let at = a.time("at", app, &seq)?;
    let mut found = vec![];
    for n in &names {
        let (clip, f) = super::graphics::fx_of(&seq, n)?;
        let c = seq.clip(clip).context("clip")?;
        let kind = &c.fx.iter().find(|e| e.id == f).context("fx")?.kind;
        ensure!(kind == "chroma_key", "fx:{f} is of type {kind}: a screen is sampled for chroma_key");
        let t = match at {
            Some(t) if pn_model::actor() != "person" => crate::there::within(&seq, c, t)?,
            t => Some(t.unwrap_or_else(|| app.playhead(&seq))).filter(|t| c.contains(*t)).unwrap_or(c.start + c.dur / 2),
        };
        let t = seq.rate.snap_down(t);
        let (color, beyond) = sample(&app.engine, &app.project(), &seq, clip, f, t, &pts)?;
        found.push((f, color, beyond, t))
    }
    let s = schemas::video_fx("chroma_key").context("chroma_key")?;
    let (_, info) = app.mutate(a, "Sample the screen", |p| {
        for (f, color, ..) in &found {
            let mut done = Ok(());
            super::params::with_fx(p, seq.id, *f, |l, i| {
                let e = &mut l[i].params;
                done = e.set(s, "color", [color[0], color[1], color[2], 1.0], None)
            })?;
            done?
        }
        Ok(())
    })?;
    let rows: Vec<Value> = found
        .iter()
        .map(|(f, c, beyond, t)| {
            let mut o = json!({"fx": format!("fx:{f}"), "color": c.map(|v| (v as f64 * 1e4).round() / 1e4), "at": time_json(&seq, *t)});
            if *beyond > 0.02 {
                o["note"] = json!("the screen is a stronger colour than a swatch can be: the nearest one is set")
            }
            o
        })
        .collect();
    Ok(with(info, json!({"sampled": rows})).into())
}
/// The colour as a swatch, and how far it is from being one.
fn sample(e: &Engine, p: &ProjectRef, seq: &SequenceRef, clip: Id, f: Id, t: Time, pts: &[[f64; 2]]) -> Result<([f32; 3], f64)> {
    let h = 540u32;
    let w = (h as f64 * seq.width.max(1) as f64 / seq.height.max(1) as f64).round() as u32;
    let plan = pn_render::Plan::build(p, seq, t, &pn_render::RenderOpts { exact: true, only: Some(clip), ..pn_render::RenderOpts::new(w, h) });
    let set = e.frames.collect(&plan);
    let shown = pn_render::automatic::picture_before(&pn_gpu::gpu().background, &plan, &e.frames.lookup(&set), clip, f)?;
    let (i, space) = shown.with_context(|| format!("nothing is there at {}: the media of clip:{clip} are missing, or it lies in a transition", tc(seq, t)))?;
    let light = |v: [f32; 4]| [0, 1, 2].map(|k| space.tf.decode((v[k] / v[3]) as f64));
    let k = seq.height.max(1) as f64 / seq.width.max(1) as f64;
    let place = match pts {
        [] => None,
        [a] => Some(([a[0] - AROUND * k, a[0] + AROUND * k], [a[1] - AROUND, a[1] + AROUND])),
        [a, b, ..] => Some(([a[0].min(b[0]), a[0].max(b[0])], [a[1].min(b[1]), a[1].max(b[1])])),
    };
    let found = match place {
        None => screen(&i, &light).context("there is neither a green nor a blue screen along the edges of the frame: give points, a place on it")?,
        Some((x, y)) => {
            let v = field(&i, &light, x, y);
            ensure!(!v.is_empty(), "nothing is there at {}: the place is transparent", tc(seq, t));
            median(v)
        }
    };
    // what a swatch means (`Ctx::linear_color`), the other way
    let l = space.gamut.to(pn_color::Gamut::Rec709).apply(found);
    let beyond = l.iter().map(|v| (-v).max(v - 1.0).max(0.0)).fold(0.0, f64::max);
    Ok((l.map(|v| Transfer::Srgb.encode(v.clamp(0.0, 1.0)) as f32), beyond))
}
