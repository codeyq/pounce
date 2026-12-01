//! The pixel readout: what is averaged and which side is read. The source side is the recording under the pointer in the camera's own code values,
//! rendered once for the frame that stands there (it is not made while playing).
use super::overlay;
use super::picture::Pic;
use super::state::Side;
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::*;
use pn_color::ColorSpace;
use pn_commands::tools::pixel;
use pn_media::Image as Img;
use pn_model::ProjectRef;
use pn_render::viewer::Probe;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};

pub const STRINGS: &[Entry] = &[
    ("readout.area", "Area", "区域"),
    ("readout.side", "Side", "读取"),
    ("readout.output", "Output", "输出"),
    ("readout.source", "Source", "源"),
    ("readout.stopped", "when playback stops", "停止播放后显示"),
    ("readout.nothing", "nothing here", "此处没有源画面"),
];
/// Half of the squares that can be chosen: 1, 3, 5, 9, 17 and 33 pixels.
pub const RADII: [u32; 6] = [0, 1, 2, 4, 8, 16];
/// What the plate says besides the values.
#[derive(Clone, Debug, Default)]
pub struct More {
    pub radius: u32,
    /// On the source side: what its values mean.
    pub source: Option<String>,
    /// They are scene light.
    pub scene: bool,
}
/// Under the switch of the readout.
pub fn choices(ui: &mut Ui, s: &mut Session) {
    let r = ui.alloc_fill(24.0);
    let r = rect(r.x + 20.0, r.y + 1.0, r.w - 20.0, 22.0);
    let names = RADII.map(|k| format!("{0} × {0}", 2 * k + 1));
    let items: Vec<Choice> = names.iter().map(|n| Choice::new(n, n)).collect();
    let mut i = RADII.iter().position(|k| *k >= s.viewer.probe_radius).unwrap_or(0);
    let half = (r.w * 0.4).floor();
    if Dropdown::new(tr("readout.area"), &items).at(rect(r.x, r.y, half - 6.0, r.h)).show(ui, &mut i).changed {
        (s.viewer.probe_radius, s.viewer.probe) = (RADII[i], true);
    }
    let items = [Choice::new("output", tr("readout.output").text), Choice::new("source", tr("readout.source").text)];
    let mut i = s.viewer.probe_side as usize;
    if Segmented::new(tr("readout.side"), &items).at(rect(r.x + half, r.y, r.w - half, r.h)).show(ui, &mut i).changed {
        (s.viewer.probe_side, s.viewer.probe) = ([Side::Output, Side::Source][i.min(1)], true);
    }
}
/// What was rendered for.
#[derive(Clone)]
struct Key {
    p: ProjectRef,
    t: Time,
    size: (u32, u32),
    /// On the source side of the viewer: this media item.
    media: Option<pn_base::Id>,
}
impl PartialEq for Key {
    fn eq(&self, o: &Key) -> bool {
        Arc::ptr_eq(&self.p, &o.p) && (self.t, self.size, self.media) == (o.t, o.size, o.media)
    }
}
/// A recording in its own code values, where it stands in the frame.
struct Layer {
    img: Img,
    space: Option<ColorSpace>,
}
type Made = Arc<Mutex<Option<(Key, Arc<Vec<Layer>>)>>>;
#[derive(Default)]
pub struct SourceSide {
    made: Made,
    busy: Arc<AtomicBool>,
}
/// Layers that are looked through.
const DEEP: usize = 4;
impl SourceSide {
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, s: &Session, pic: &Pic, m: Vec2, output: Option<Probe>, radius: u32, timeline: bool) {
        let more = More { radius, ..More::default() };
        if s.viewer.probe_side == Side::Output {
            if let Some(v) = output {
                overlay::readout(ui, pic, Some(&v), m, &more);
            }
            return;
        }
        let say = |k: &'static str| More { source: Some(tr(k).text.into()), ..more.clone() };
        let Some(f) = &pic.frame else { return };
        if s.f.playing {
            return overlay::readout(ui, pic, None, m, &say("readout.stopped"));
        }
        let size = (f.tex.width(), f.tex.height());
        // of a reel: the clip that is shown, at its own time
        let (item, t) = match s.reel_at(f.t).filter(|_| !timeline) {
            Some((m, t)) => (Some(m), t),
            None => (s.source_item(), f.t),
        };
        let media = (!timeline).then(|| item.as_ref().map_or(0, |m| m.id));
        let key = Key { p: s.f.p.clone(), t, size, media };
        let have = self.made.lock().clone();
        let Some((k, layers)) = have.filter(|(k, _)| (k.t, k.size, k.media) == (key.t, key.size, key.media)) else {
            return self.make(ui, s, key, item);
        };
        if k != key {
            // the project changed: what was made is shown until it is made again
            self.make(ui, s, key, item);
        }
        let at = pic.frac(m);
        let (x, y) = (((at.x * size.0 as f32) as u32).min(size.0 - 1), ((at.y * size.1 as f32) as u32).min(size.1 - 1));
        let Some(l) = layers.iter().find(|l| pixel::mean(&l.img, x, y, 0)[3] >= 0.5) else {
            return overlay::readout(ui, pic, None, m, &say("readout.nothing"));
        };
        let space = l.space.unwrap_or(pn_color::space(&s.f.p.color_shown().output));
        let v = Probe::new(x, y, pixel::mean(&l.img, x, y, radius), space, s.f.p.color_shown().peak_nits);
        let name = l.space.and_then(pn_color::space_def).map_or("—", |d| d.name).to_string();
        overlay::readout(ui, pic, Some(&v), m, &More { source: Some(name), scene: l.space.is_some_and(pixel::scene), ..more });
    }
    /// In the background, one at a time; the last one wins.
    fn make(&self, ui: &Ui, s: &Session, key: Key, item: Option<Arc<pn_model::MediaItem>>) {
        if self.busy.swap(true, AcqRel) {
            return;
        }
        let (made, busy, wake, app, seq) = (self.made.clone(), self.busy.clone(), ui.waker(), s.app.clone(), s.f.seq.clone());
        let item = item.filter(|_| key.media.is_some());
        sys::spawn("viewer.source", sys::Qos::UserInitiated, move || {
            let (w, h) = key.size;
            let layers = match (item, &seq) {
                (Some(m), _) => pixel::media(&app, &key.p, &m, key.t, w, h).map(|(img, space)| vec![Layer { img, space: Some(space) }]),
                (None, Some(q)) => {
                    let ids = pixel::layers(&key.p, q, key.t);
                    ids.into_iter().take(DEEP).map(|id| pixel::source(&app.engine, &key.p, q, key.t, id, w, h).map(|(img, space)| Layer { img, space })).collect()
                }
                _ => Ok(vec![]),
            };
            match layers {
                Ok(v) => *made.lock() = Some((key, Arc::new(v))),
                Err(e) => logw!("viewer", "the source side: {e:#}"),
            }
            busy.store(false, Release);
            wake.wake();
        });
    }
}
