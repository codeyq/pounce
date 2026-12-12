//! Scans of film negatives as the scene was: the first node of each photo turns density into light, by what the scan itself shows (the base where nothing was
//! exposed, the thinnest and the densest part), so that each frame of a roll is its own.
use super::*;
use crate::key_pick::source;
use pn_color::ColorSpace;
use pn_model::NodeType;

/// What the node is called.
pub const NEGATIVE: &str = "Negative";
pub(super) const FILM: &[&str] = &["colour", "bw"];
/// Share of the picture at each end that is no measure: dust, holes, the edge of the holder.
const ENDS: f64 = 0.005;

/// The node of a photo that turns it, if it has one.
pub fn of_photo(c: &Clip) -> Option<Id> {
    c.grade.as_ref()?.nodes.iter().find(|n| n.kind == NodeType::Fx && n.fx == "negative").map(|n| n.id)
}
struct Measured {
    base: [f32; 3],
    thin: [f32; 3],
    dense: [f32; 3],
}
fn at(v: &mut [f32], share: f64) -> f32 {
    let n = ((v.len() as f64 * share) as usize).min(v.len() - 1);
    *v.select_nth_unstable_by(n, f32::total_cmp).1
}
/// From the picture that reaches the node: `base`, a place of film without picture, else the brightest of what the scan shows.
fn measure(px: &[[f32; 4]], (w, h): (usize, usize), space: ColorSpace, base: Option<[f64; 2]>) -> Result<Measured> {
    let lin: Vec<[f32; 3]> = px.iter().map(|p| [0, 1, 2].map(|k| (space.tf.decode(p[k] as f64) as f32).max(1e-7))).collect();
    let base = match base {
        Some([x, y]) => crate::key_pick::mean(&lin, (w, h), x as f32, y as f32, 3),
        None => {
            // squares of eight, the brightest of them
            let (nx, ny) = (w / 8, h / 8);
            let mut sq: Vec<(f32, [f32; 3])> = (0..nx * ny)
                .map(|i| {
                    let (x0, y0) = ((i % nx) * 8, (i / nx) * 8);
                    let mut s = [0f32; 3];
                    (0..64).for_each(|k| { let p = lin[(y0 + k / 8) * w + x0 + k % 8]; (0..3).for_each(|c| s[c] += p[c] / 64.0) });
                    (s[0] + s[1] + s[2], s)
                })
                .collect();
            ensure!(!sq.is_empty(), "the photo is too small");
            sq.sort_by(|a, b| b.0.total_cmp(&a.0));
            let n = (sq.len() / 500).max(1);
            let mut b = [0f32; 3];
            sq[..n].iter().for_each(|x| (0..3).for_each(|c| b[c] += x.1[c] / n as f32));
            b
        }
    };
    ensure!(base.iter().all(|v| *v > 1e-5), "that place is black: film without picture lets light through");
    let mut d: [Vec<f32>; 3] = Default::default();
    for p in &lin {
        (0..3).for_each(|c| d[c].push((base[c] / p[c]).log2()))
    }
    let thin = [0, 1, 2].map(|c| at(&mut d[c], ENDS).max(0.0));
    let dense = [0, 1, 2].map(|c| at(&mut d[c], 1.0 - ENDS));
    ensure!((0..3).all(|c| dense[c] - thin[c] > 0.25), "the photo has no picture on the film: it is as dense everywhere");
    Ok(Measured { base, thin, dense })
}
/// `photo op=negative`: ids | album, film?, base? [x, y], off?
pub(super) fn negative(app: &App, a: &Args) -> Result<Out> {
    let p0 = app.begun();
    let list = photos(&p0, a)?;
    ensure!(!list.is_empty(), "there is no photo in it");
    let film = a.str("film").unwrap_or("colour");
    let kind = FILM.iter().position(|f| *f == film).with_context(|| format!("film: '{film}' is none of {}", FILM.join(", ")))?;
    let base: Vec<f64> = a.list("base").iter().filter_map(Value::as_f64).collect();
    ensure!(a.get("base").is_none() || base.len() == 2 && base.iter().all(|v| (0.0..=1.0).contains(v)), "base: [x, y] from 0 to 1 of what is seen of the photo, a place of film without picture");
    if a.bool("off") == Some(true) {
        let had: Vec<(Id, Id, Id)> = list.iter().filter_map(|x| of_photo(&x.1).map(|n| (x.0.id, x.1.id, n))).collect();
        ensure!(!had.is_empty(), "none of these photos is turned from a negative");
        let (_, info) = app.mutate(a, "Film negative", |p| had.iter().try_for_each(|(s, c, n)| ed::remove_node(p, *s, *c, *n)))?;
        return Ok(with(info, json!({"plain": had.iter().map(|x| cid(x.1)).collect::<Vec<_>>()})).into());
    }
    // each one by itself: every frame of a roll was exposed otherwise
    let mut p = Project::clone(&p0);
    let mut found = vec![];
    for (s, c) in &list {
        let n = match of_photo(c) {
            Some(n) => n,
            None => ed::add_node(&mut p, s.id, c.id, NodeType::Corrector, 0, false, false)?,
        };
        let seq = p.seq(s.id).context("album")?.clone();
        let clip = seq.clip(c.id).context("photo")?.clone();
        let m = p.media.get(&c.media).context("media")?.clone();
        let src = source(&app.engine, &std::sync::Arc::new(p.clone()), &seq, c.id, n, moment(&seq, &clip))?;
        // a place of what is seen, in the picture that reaches the node, which is all of the file
        let at = base.get(..2).map(|b| {
            let [x, y, w, h] = part(&seq, &clip, &m);
            [x as f64 + b[0] * w as f64, y as f64 + b[1] * h as f64]
        });
        let got = measure(&src.px, (src.w, src.h), src.space, at).with_context(|| format!("'{}'", m.name))?;
        found.push((s.id, c.id, got));
    }
    let schema = pn_model::schemas::video_fx("negative").context("negative")?;
    let (made, info) = app.mutate(a, "Film negative", |p| {
        found
            .iter()
            .map(|(s, c, got)| {
                let n = match p.seq(*s).and_then(|q| q.clip(*c)).and_then(|c| of_photo(c)) {
                    Some(n) => n,
                    None => ed::add_node(p, *s, *c, NodeType::Corrector, 0, false, false)?,
                };
                ed::mutate_graph(p, *s, *c, n, |g| {
                    let node = crate::there::node(g, n)?;
                    if node.kind != NodeType::Fx {
                        (node.kind, node.fx, node.label) = (NodeType::Fx, "negative".into(), NEGATIVE.into());
                        node.params = Default::default();
                        schemas::begin("negative", &mut node.params)
                    }
                    node.params.set_f(schema, "film", kind as f32)?;
                    for (k, v) in [("base", got.base), ("thin", got.thin), ("dense", got.dense)] {
                        node.params.set_json(schema, k, &json!(v), None)?
                    }
                    Ok(())
                })?;
                Ok(json!({"clip": cid(*c), "node": format!("node:{c}/{n}"), "base": got.base.map(|v| round(v as f64, 4)), "thin": got.thin.map(|v| round(v as f64, 2)), "dense": got.dense.map(|v| round(v as f64, 2))}))
            })
            .collect::<Result<Vec<_>>>()
    })?;
    Ok(with(info, json!({"film": film, "photos": made})).into())
}
