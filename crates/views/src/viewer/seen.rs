//! What is seen in the pictures of a recording (ai-ocr-objects), over the source viewer: a box around every text and thing at the moment that is shown, and the way to
//! the places of a word that is looked for in the pool.
use crate::session::{Axis, Session};
use crate::viewer::picture::Pic;
use pn_base::*;
use pn_engine::query::{Query, sight_text};
use pn_model::seen::{Sight, What};
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("seen.title", "Seen in the pictures", "画面内容"),
    ("seen.none", "No text and nothing known in its pictures", "画面中没有文字和可识别的物体"),
    ("seen.more", "{n} more", "另有 {n} 处"),
];
/// What is looked for in the pool, as it was read last.
#[derive(Clone, Default)]
pub struct Sought {
    text: String,
    words: Vec<String>,
}
impl Sought {
    pub fn set(&mut self, text: &str) {
        if self.text != text {
            *self = Sought { text: text.into(), words: Query::parse(text).sought().into_iter().map(str::to_string).collect() }
        }
    }
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
    /// How many of the words it has.
    pub fn of(&self, kind: What, s: &Sight) -> usize {
        if self.words.is_empty() {
            return 0;
        }
        let t = sight_text(kind, s);
        self.words.iter().filter(|w| t.contains(w.as_str())).count()
    }
    /// Where a recording shows most of them, first.
    pub fn first(&self, m: &MediaItem) -> Option<Time> {
        let best = m.sights().map(|(k, s)| (self.of(k, s), s.from)).filter(|x| x.0 > 0);
        best.min_by_key(|x| (std::cmp::Reverse(x.0), x.1)).map(|x| x.1)
    }
}
/// The boxes of the moment. What is looked for is marked and has its words, also when the others are hidden.
pub fn paint(ui: &mut Ui, s: &Session, axis: Axis, t: Time, pic: &Pic) {
    let Some(m) = s.f.p.media.get(&s.source.media).filter(|m| axis == Axis::Source && !m.seen.is_empty()) else { return };
    let th = ui.theme;
    let now: Vec<(What, &Sight, bool)> = m
        .seen
        .iter()
        .filter(|x| x.is_of(m))
        .flat_map(|x| x.at(t).map(move |y| (x.kind, y)))
        .filter(|x| !x.1.everywhere())
        .map(|(k, x)| (k, x, s.media.sought.of(k, x) > 0))
        .filter(|x| x.2 || s.overlays.seen)
        .collect();
    if now.is_empty() {
        return;
    }
    ui.draw.push_clip(pic.area);
    for (_, x, sought) in &now {
        let [a, b, w, h] = x.at(t);
        let (p, q) = (pic.at(a, b), pic.at(a + w, b + h));
        let r = ui.draw.snap_rect(Rect::from_points(p, q));
        let c = if *sought { th.accent } else { th.osc_line };
        // (a line of black beside it: it is seen on any picture)
        ui.draw.stroke(r.inset(-2.0), 0.0, 1.0, th.bg_black.alpha(0.5));
        ui.draw.stroke(r.inset(-1.0), 0.0, if *sought { 2.0 } else { 1.0 }, c);
        if *sought {
            ui.plate(r.x, r.b() + 4.0, &x.text, T11);
        }
    }
    ui.draw.pop_clip();
    ui.node(pn_ui::core::Id::NONE, "seen", pic.rect, Role::Custom, tr("seen.title").text, |n| {
        n.value(now.iter().map(|x| if x.2 { format!("[{}]", x.1.text) } else { x.1.text.clone() }).collect::<Vec<_>>().join(" | "));
    });
}
