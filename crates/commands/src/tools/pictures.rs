//! A rendered picture for whoever reads something from it (`pn_engine::Picture`), and the words of what it lacks.
use super::*;
use pn_engine::Picture;
use pn_media::Image as Img;
use pn_render::RenderOpts;

pub(crate) struct Pic {
    pub image: Img,
    pub warnings: Vec<String>,
    /// `damage` and `no_picture`.
    said: Value,
    /// Why this is no picture, and the word for it.
    why: Option<(String, String)>,
    /// An effect is missing from it.
    undrawn: Option<String>,
}
impl From<Picture> for Pic {
    fn from(p: Picture) -> Pic {
        let mut said = json!({});
        view::told(&mut said, &p);
        let word = p.missing().next().map_or("incomplete", |f| f.fault.word()).to_string();
        let why = p.whole().err().map(|e| (e.to_string(), word));
        let undrawn = pn_engine::drawn(&p.info).err().map(|e| e.to_string());
        let mut warnings = view::standing(&p);
        warnings.extend(p.info.warnings);
        Pic { image: p.image, warnings, said, why, undrawn }
    }
}
/// A picture in another size: every pixel is the mean of what it covers.
fn means(i: &Img, w: u32, h: u32) -> Img {
    let span = |n: u32, of: u32, k: u32| {
        let (a, b) = (k as f64 * of as f64 / n as f64, (k + 1) as f64 * of as f64 / n as f64);
        (a as u32..(b.ceil() as u32).clamp(a as u32 + 1, of)).map(move |x| (x, ((x + 1) as f64).min(b) - (x as f64).max(a))).filter(|x| x.1 > 0.0).collect::<Vec<_>>()
    };
    let (xs, ys): (Vec<_>, Vec<_>) = ((0..w).map(|k| span(w, i.w, k)).collect(), (0..h).map(|k| span(h, i.h, k)).collect());
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in &ys {
        for x in &xs {
            let (mut s, mut all) = ([0f64; 4], 0.0);
            for (j, a) in y {
                for (k, b) in x {
                    let p = i.px[(j * i.w + k) as usize];
                    (0..4).for_each(|c| s[c] += p[c] as f64 * a * b);
                    all += a * b
                }
            }
            px.push(s.map(|v| (v / all.max(1e-12)) as f32))
        }
    }
    Img { w, h, px, color_space: i.color_space.clone() }
}
impl Pic {
    /// Refuses a picture that lacks something: its numbers would be those of the field that stands for it.
    pub fn whole(&self) -> Result<()> {
        match &self.why {
            None => Ok(()),
            Some((w, _)) => bail!("{w}"),
        }
    }
    /// Refuses a picture that lacks an effect, where it would be kept (`Picture::to_keep`).
    pub fn drawn(&self) -> Result<()> {
        match &self.undrawn {
            None => Ok(()),
            Some(w) => bail!("{w}"),
        }
    }
    /// The word for why there is no picture.
    pub fn word(&self) -> Option<String> {
        self.why.as_ref().map(|w| w.1.clone())
    }
    pub fn told(&self, o: &mut Value) {
        for (k, v) in self.said.as_object().into_iter().flatten() {
            o[k.as_str()] = v.clone()
        }
    }
    pub fn damage(&self) -> Value {
        self.said["damage"].clone()
    }
    /// A frame of the state the command sees: inside a batch or a preview that is the draft, with its group grades and colour settings.
    pub fn at(app: &App, seq: &SequenceRef, t: Time, o: &RenderOpts) -> Result<Pic> {
        Ok(view::shot(app, seq, t, o)?.into())
    }
    /// A frame of another state of the project.
    pub fn of(app: &App, p: &ProjectRef, seq: &SequenceRef, t: Time, o: &RenderOpts) -> Result<Pic> {
        Ok(app.engine.picture(&pn_render::Plan::build(p, seq, seq.rate.snap_down(t), o))?.into())
    }
    /// The picture of a still, as it was kept, as large as a cell.
    pub fn of_file(f: &std::path::Path, cell: (u32, u32)) -> Result<Pic> {
        let i = pn_media::load_image(f).with_context(|| format!("the picture of the still is not there ({})", f.display()))?;
        let (w, h) = view::within(cell, i.w as f64 / i.h.max(1) as f64);
        let image = if (i.w, i.h) == (w, h) { i } else { means(&i, w, h) };
        Ok(Pic { image, warnings: vec![], said: json!({}), why: None, undrawn: None })
    }
    /// A frame of a media item at a time of its own, through its default transform.
    pub fn of_media(app: &App, m: &MediaItem, t: Time, o: &RenderOpts) -> Result<Pic> {
        Ok(view::media_frame(app, &app.project(), m, t, o)?.into())
    }
}
