//! Marks of the pace (a setting): long and short shots, jump cuts and what is shown twice, along the foot of the clips. Worked out when the timeline becomes
//! another one, and not at all while it is off.
use super::prelude::*;
use pn_model::cut_pace::{self as pace, Pace};

#[derive(Default)]
pub struct Marks {
    /// The timeline itself is held: another one never has its place.
    key: Option<(SequenceRef, u32, u32)>,
    of: HashMap<Id, Vec<Pace>>,
}
impl Marks {
    pub fn refresh(&mut self, s: &Session, seq: &SequenceRef) {
        let p = &s.prefs;
        if !p.timeline_pace {
            if self.key.take().is_some() {
                self.of.clear()
            }
            return;
        }
        let (long, short) = (p.timeline_pace_long.to_bits(), p.timeline_pace_short.to_bits());
        let same = self.key.as_ref().is_some_and(|k| Arc::ptr_eq(&k.0, seq) && (k.1, k.2) == (long, short));
        // (not in the middle of a drag)
        if same || self.key.is_some() && s.dragging() {
            return;
        }
        self.key = Some((seq.clone(), long, short));
        self.of.clear();
        let l = pace::Limits { long: Time::from_secs(p.timeline_pace_long as f64), short: seq.rate.from_frame(p.timeline_pace_short.round() as i64) };
        let (shots, flagged) = pace::check(seq, l);
        for x in flagged {
            for c in &shots[x.shot].clips {
                let v = self.of.entry(*c).or_default();
                if !v.contains(&x.what) {
                    v.push(x.what)
                }
            }
        }
    }
    pub fn is_empty(&self) -> bool {
        self.of.is_empty()
    }
    pub fn of(&self, clip: Id) -> &[Pace] {
        self.of.get(&clip).map_or(&[], |v| v.as_slice())
    }
    /// What they say of a clip.
    pub fn words(&self, clip: Id) -> Vec<&'static str> {
        self.of(clip).iter().map(|p| tr(match p { Pace::Long => "tl.pace_long", Pace::Short => "tl.pace_short", Pace::Jump => "tl.pace_jump_cut", Pace::Repeat => "tl.pace_repeated" }).text).collect()
    }
    /// A bar for each along the foot of the clip, and the words where there is room.
    pub(super) fn paint(&self, ui: &mut Ui, list: &[super::clip::Vis]) {
        let t = ui.theme;
        for v in list {
            let marks = self.of(v.c.id);
            if marks.is_empty() {
                continue;
            }
            let mut b = v.parts.body;
            for p in marks {
                ui.draw.rect(b.cut_b(2.0), Marks::color(t, *p));
            }
            let words = self.words(v.c.id).join(" · ");
            let w = (ui.draw.text.width(&words, N10) + 8.0).ceil();
            let r = rect(v.r.x + 2.0, b.b() - 14.0, w, 13.0);
            if v.r.w >= w + 4.0 && b.h >= 28.0 {
                ui.draw.rrect(r, R2, t.bg_app.alpha(0.8));
                ui.draw.text_in(r, &words, N10, t.text_1, Align::Center);
            }
            ui.node(pn_ui::prelude::Id::NONE, ("pace", v.c.id), v.r, Role::Text, &words, |n| {
                n.flag(Flags::OFF, false);
            });
        }
    }
    pub fn color(t: &Theme, p: Pace) -> Color {
        match p {
            Pace::Long => t.warn,
            Pace::Short => t.err,
            Pace::Jump => t.accent,
            Pace::Repeat => t.text_2,
        }
    }
}
