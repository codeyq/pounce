//! Files out of a composition (comp-io): `comp op=write` makes the pictures of its saver nodes, frame by frame, as `frame_save node=` makes the picture of a
//! node, and writes them where they say, with their numbers; at one moment alone it is one picture, for an editor of pictures.
use super::*;
use pn_model::comp_io::{FORMATS, frame_path};
use pn_render::RenderOpts;

pub(super) fn write(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let id = super::comp::comp_id(app, a)?;
    let g = p.comp(id).context("composition")?;
    let savers: Vec<&CompNode> = match super::comp::node_id(a, "node")? {
        Some(n) => {
            let x = g.find(n).with_context(|| format!("there is no node {n} in comp:{id}"))?;
            ensure!(x.kind == "saver", "{} is no saver: it writes nothing (add one: kind saver)", x.title());
            vec![x]
        }
        None => g.all_nodes().into_iter().filter(|n| n.kind == "saver" && n.enabled).collect(),
    };
    ensure!(!savers.is_empty(), "comp:{id} has no saver: add one (kind saver) behind what is to be written");
    // the clip of this timeline that shows it: all of it, or the moment `at`
    let users: Vec<&ClipRef> = p.comp_users(id).into_iter().filter(|u| u.0 == seq.id).filter_map(|u| seq.clip(u.1)).collect();
    let at = a.time("at", app, &seq)?;
    let clip = match at {
        Some(t) => users.iter().find(|k| k.contains(t)).with_context(|| format!("no clip of this timeline shows comp:{id} at {}", tc(&seq, t)))?,
        None => users.first().with_context(|| format!("no clip of this timeline shows comp:{id}: place(source={{comp}}) or comp(op=effect)"))?,
    };
    let rate = seq.rate;
    let (first, last) = match at {
        Some(t) => (rate.to_frame(t), rate.to_frame(t)),
        None => (rate.to_frame_round(clip.start), rate.to_frame_round(clip.end()) - 1),
    };
    let fx = if clip.kind == ClipKind::Comp && clip.comp == id { None } else { clip.fx.iter().find(|f| f.comp == id).map(|f| f.id) };
    let mut rows = vec![];
    for s in &savers {
        let x = P::of(s);
        let pattern = x.text("path");
        ensure!(!pattern.trim().is_empty(), "{} has no file to write: set its path (a file with #### for the number of the frame)", s.title());
        let (format, ext) = FORMATS[x.i("format").clamp(0, FORMATS.len() as i64 - 1) as usize];
        let space = match x.text("space").trim() {
            "" => None,
            id => Some(pn_color::find_space(id).with_context(|| format!("{}: there is no colour space '{id}'", s.title()))?.id.to_string()),
        };
        let shown = std::sync::Arc::new(pn_model::edit::at_comp_node(&p, seq.id, clip.id, fx, id, s.id)?);
        let on = shown.seq(seq.id).cloned().context("timeline")?;
        let o = RenderOpts { exact: true, quality: pn_render::Quality::High, transparent: true, only: Some(clip.id), output: space.clone(), beyond: format == "exr", ..RenderOpts::new(seq.width, seq.height) };
        let mut written = vec![];
        for f in first..=last {
            ensure!(!(c.cancelled)(), "cancelled after {} pictures", written.len());
            // numbers of the frames of the composition, from its first
            let n = x.i("first") + f - rate.to_frame_round(clip.start);
            let path = abs_path(&frame_path(pattern, n));
            ensure!(file_ext(&path.to_string_lossy()) == ext, "{}: {} is to end in .{ext} (format {format})", s.title(), path.display());
            let t = rate.from_frame(f);
            let pic = pn_gpu::autorelease(|| app.engine.picture_in(&pn_render::Plan::build(&shown, &on, t, &o), pn_gpu::fmt::RGBA32F))?;
            pic.whole()?;
            let img = pic.image;
            let d = match format {
                "exr" => pn_media::encode_exr(&img, true, pn_media::Exr::default())?,
                "tiff16" => pn_media::encode_image_with_alpha(&img, pn_media::ImageFormat::Tiff16, 1.0)?,
                "png16" => pn_media::encode_image_with_alpha(&img, pn_media::ImageFormat::Png16, 1.0)?,
                _ => pn_media::encode_image(&img, pn_media::ImageFormat::Dpx10, 1.0)?,
            };
            if let Some(d) = path.parent().filter(|d| !d.is_dir()) {
                crate::files::may_put(app, a, &path)?;
                pn_base::ground::folder(d)?;
            }
            crate::files::put(app, a, &path, &d)?;
            (c.progress)((f - first + 1) as f64 / (last - first + 1) as f64, &s.title());
            written.push(path)
        }
        rows.push(json!({"node": format!("comp:{id}/{}", s.id), "files": written.len(), "first": written.first(), "last": written.last(), "space": space.unwrap_or_else(|| app.project().color_of(&seq).output.clone())}));
    }
    Ok(json!({"comp": format!("comp:{id}"), "clip": cid(clip.id), "written": rows}).into())
}
/// Parameters of a node as they are (a saver has nothing that moves).
struct P<'a>(&'a CompNode);
impl<'a> P<'a> {
    fn of(n: &'a CompNode) -> P<'a> {
        P(n)
    }
    fn schema(&self) -> &'static pn_model::params::ParamSchema {
        pn_model::comp_kinds::kind("saver").map(|k| k.schema).unwrap_or_else(pn_model::schemas::node)
    }
    fn text(&self, id: &str) -> &'a str {
        self.0.params.text(id)
    }
    fn i(&self, id: &str) -> i64 {
        self.0.params.value(self.schema(), id, Time::ZERO)[0] as i64
    }
}
