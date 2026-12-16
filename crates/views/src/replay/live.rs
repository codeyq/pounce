//! While an agent works: what it changes is marked where the person sees it (`agent.watch`). Nothing is pressed, chosen, opened or scrolled, the pointer and the keyboard stay the
//! person's; what is on another page is a mark on the switcher of the pages. Off is off: nothing is looked at.
use crate::session::{Page, Session};
use pn_ui::i18n::{pick, tr};
use pn_ui::prelude::*;

const KEY: &str = "agent/watch";
/// How long a mark stands, seconds.
const STAYS: f64 = 2.2;

#[derive(Default)]
pub struct Live {
    /// The first call that was not looked at yet, and the revision of the log.
    next: Option<u64>,
    rev: u64,
    marks: Vec<Mark>,
    /// The tree is recorded on account of this.
    records: bool,
}
struct Mark {
    /// The addresses of what was changed.
    of: Vec<String>,
    page: Option<Page>,
    text: String,
    since: f64,
}
pub fn on(ui: &Ui) -> bool {
    ui.persist.bool(KEY).unwrap_or(false)
}
pub fn set(ui: &mut Ui, on: bool) {
    ui.persist.set_bool(KEY, on)
}
/// Once per pass, after the panels of the person's own window.
pub(crate) fn frame(l: &mut Live, s: &Session, ui: &mut Ui) {
    if !on(ui) {
        if l.next.is_some() || l.records {
            stop(l, ui)
        }
        return;
    }
    let act = &s.app.activity;
    let rev = act.revision();
    if l.rev != rev || l.next.is_none() {
        l.rev = rev;
        let log = act.log();
        // (what was done before it was switched on is not shown)
        let next = l.next.unwrap_or(u64::MAX);
        let now = ui.time();
        for o in log.iter().filter(|o| o.id >= next && o.changed() && !o.running()) {
            let states = s.app.engine.doc.history();
            let at = |serial: u64| states.iter().position(|e| e.serial == serial).and_then(|i| s.app.engine.doc.state(i));
            let (Some(a), Some(b)) = (at(o.before), at(o.after)) else { continue };
            let changes = super::changes::between(&a, &b);
            let q = b.active().cloned();
            let mut of: Vec<String> = changes.iter().take(60).map(|c| c.addr(q.as_deref())).collect();
            of.extend(changes.iter().take(60).map(|c| super::changes::object(q.as_deref(), &c.obj)));
            of.dedup();
            let page = changes.first().map(|c| super::plan::home_page(c, q.as_deref()));
            l.marks.push(Mark { of, page, text: format!("{} · {}", crate::agent::who(&o.client), pick(o.title, o.title_zh)), since: now });
        }
        // (a call that runs is looked at again when it is over)
        let done = log.iter().take_while(|o| !o.running()).last().map_or(0, |o| o.id + 1);
        l.next = Some(done.max(l.next.unwrap_or(0)));
        let n = l.marks.len();
        l.marks.drain(..n.saturating_sub(12));
    }
    let now = ui.time();
    l.marks.retain(|m| now - m.since < STAYS);
    // the places of things are known while there is something to mark
    let want = !l.marks.is_empty() || act.running() > 0;
    if want && !ui.recording() {
        ui.set_recording(true);
        l.records = true;
    } else if !want && std::mem::take(&mut l.records) {
        ui.set_recording(false);
    }
    if l.marks.is_empty() {
        return;
    }
    ui.repaint();
    draw(l, s, ui, now)
}
fn stop(l: &mut Live, ui: &mut Ui) {
    if l.records {
        ui.set_recording(false);
    }
    *l = Live::default();
}
fn draw(l: &Live, s: &Session, ui: &mut Ui, now: f64) {
    let t = ui.theme;
    let mut put: Vec<(Rect, f32, Option<String>)> = vec![];
    for m in &l.marks {
        let k = (1.0 - ((now - m.since) / STAYS) as f32).clamp(0.0, 1.0);
        let here: Vec<Rect> = ui.tree().nodes.iter().filter(|n| n.win == WindowId::MAIN && n.visible.w > 3.0 && n.visible.h > 3.0 && m.of.contains(&n.addr)).map(super::plan::spot).take(40).collect();
        if here.is_empty() {
            // it is elsewhere: its page is marked
            let page = m.page.filter(|p| *p != s.page);
            let id = page.map(|p| format!("page.{}", p.id()));
            let r = id.and_then(|id| ui.tree().nodes.iter().find(|n| n.command == id && !n.visible.is_empty()).map(|n| n.visible));
            put.extend(r.map(|r| (r, k, None)));
            continue;
        }
        let mut first = Some(m.text.clone());
        put.extend(here.into_iter().map(|r| (r, k, first.take())));
    }
    ui.above_world(rect(0.0, 0.0, 0.0, 0.0), false, |ui| {
        ui.push_scope_id(Id::new("live"), "live");
        for (i, (r, k, text)) in put.iter().enumerate() {
            ui.draw.push_alpha(if ui.reduced_motion() { 1.0 } else { k.sqrt() });
            ui.draw.stroke(rect(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0), R4, 1.5, t.info);
            ui.node(Id::NONE, ("mark", i), *r, Role::Image, tr("replay.live_on").text, |_| {});
            if let Some(x) = text {
                let w = (ui.draw.text.width(x, T10).ceil() + 12.0).min(260.0);
                let full = ui.screen();
                let b = rect(r.x.min(full.r() - w - 4.0).max(4.0), if r.y > 24.0 { r.y - 21.0 } else { r.b() + 4.0 }, w, 17.0);
                ui.draw_popover(b, R4);
                ui.draw.text_elided(b.inset2(6.0, 0.0), x, T10, t.text_2, Align::Left, Elide::End);
            }
            ui.draw.pop_alpha();
        }
        ui.pop_scope();
    });
}
