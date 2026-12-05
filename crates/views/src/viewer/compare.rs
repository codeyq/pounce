//! The reference of a comparison (C-46 wipe compare) and the key of a node over the picture: second pictures that belong to exactly the frame
//! that is shown.
use crate::objects::Obj;
use crate::session::Session;
use crate::viewer::renders::{Renders, Want};
use crate::viewer::state::{Reference, Wipe};
use pn_base::*;
use pn_engine::playback::ViewerFrame;
use pn_model::*;
use pn_render::scopes::Source as Shot;
use pn_render::viewer::Compare as Mode;
use pn_ui::prelude::{Vec2, tr, trf};
use std::collections::VecDeque;
use std::sync::Arc;

pub const REFERENCE: u32 = 1;
pub const KEY: u32 = 2;
/// The angle of a line with the other picture at its left.
pub const BEFORE: f32 = 180.0;
/// Frames kept so that a second picture that is a little late still finds its partner.
const KEEP: usize = 6;

#[derive(Default)]
pub struct Compare {
    past: VecDeque<Arc<ViewerFrame>>,
    /// Project with another version of the target clip: what it was made from and the result.
    version: Option<(ProjectRef, Id, u32, ProjectRef)>,
    /// Project without a node: what it was made from, the node and the result.
    without: Option<(ProjectRef, (Id, Id), ProjectRef)>,
}
/// The frame to show and what stands beside it.
pub struct Pair {
    pub frame: Arc<ViewerFrame>,
    pub other: Option<Shot>,
}
impl Compare {
    /// The second picture for the frame shown. While playing it may be a few frames late: then the frame it belongs to is shown, so that
    /// both always show the same moment.
    pub fn pair(&mut self, r: &Renders, slot: u32, want: Want, frame: &Arc<ViewerFrame>, playing: bool) -> Pair {
        if self.past.back().is_none_or(|f| f.serial != frame.serial) {
            self.past.push_back(frame.clone());
            while self.past.len() > KEEP {
                self.past.pop_front();
            }
        }
        let still = matches!(want, Want::File { .. });
        let (done, fresh) = r.get(slot, want);
        let Some(d) = done else { return Pair { frame: frame.clone(), other: None } };
        if still || fresh || !playing {
            // paused: the old reference stays until the new one is there
            return Pair { frame: frame.clone(), other: d.shot.clone() };
        }
        let partner = d.t().and_then(|t| self.past.iter().rev().find(|f| f.t == t));
        Pair { frame: partner.unwrap_or(frame).clone(), other: d.shot.clone() }
    }
    pub fn forget(&mut self, r: Option<&Renders>) {
        if !self.past.is_empty() {
            self.past.clear();
            if let Some(r) = r {
                r.clear(REFERENCE);
                r.clear(KEY);
            }
        }
    }
    /// What the chosen reference asks to be made for the frame on screen. Err: why there is none.
    pub fn want(&mut self, s: &Session, seq: Id, f: &ViewerFrame) -> Result<Want, &'static str> {
        let frame = |project: ProjectRef, ungraded: bool| Want::Frame {
            project,
            seq,
            t: f.t,
            w: f.tex.width(),
            h: f.tex.height(),
            only: None,
            ungraded,
            key: None,
            draft: false,
        };
        match s.viewer.reference {
            // a photo before anybody changed it is the one that came in, not the bare file
            Reference::Ungraded if s.f.p.seq(seq).is_some_and(|q| q.album) => {
                let c = s.clip_under_playhead().ok_or("reason.no_clip")?;
                let hit = self.version.as_ref().filter(|x| Arc::ptr_eq(&x.0, &s.f.p) && (x.1, x.2) == (c.id, u32::MAX)).map(|x| x.3.clone());
                let p = match hit {
                    Some(p) => p,
                    None => {
                        let p = Arc::new(pn_commands::tools::photo_copy::before(&s.f.p, seq, c.id).map_err(|_| "reason.no_clip")?);
                        self.version = Some((s.f.p.clone(), c.id, u32::MAX, p.clone()));
                        p
                    }
                };
                Ok(frame(p, false))
            }
            Reference::Ungraded => Ok(frame(s.f.p.clone(), true)),
            Reference::Still(id) => {
                let still = s.f.p.stills.iter().find(|x| x.id == id).ok_or("viewer.no_still")?;
                let frame = s.seq().map_or((0, 0), |q| (q.width, q.height));
                Ok(Want::File { path: still.image_path.clone().into(), space: s.f.p.color_shown().output.clone(), peak: s.f.p.color_shown().peak_nits, sizing: still.sizing.clone(), frame })
            }
            Reference::Version(v) => {
                let c = s.target_clip().ok_or("reason.no_clip")?;
                let g = pn_commands::tools::color::version_grade(&s.f.p, &c, v as usize).ok_or("viewer.no_version")?;
                let hit = self.version.as_ref().filter(|x| Arc::ptr_eq(&x.0, &s.f.p) && x.1 == c.id && x.2 == v).map(|x| x.3.clone());
                let p = match hit {
                    Some(p) => p,
                    None => {
                        let mut p = (*s.f.p).clone();
                        if let Ok(k) = p.clip_mut(seq, c.id) {
                            k.grade = Some(g)
                        }
                        let p = Arc::new(p);
                        self.version = Some((s.f.p.clone(), c.id, v, p.clone()));
                        p
                    }
                };
                Ok(frame(p, false))
            }
            Reference::Node => {
                let n = s.target_node().filter(|n| n.1 != 0).ok_or("grade.choose_nodes")?;
                let hit = self.without.as_ref().filter(|x| Arc::ptr_eq(&x.0, &s.f.p) && x.1 == n).map(|x| x.2.clone());
                let p = match hit {
                    Some(p) => p,
                    None => {
                        let p = Arc::new(pn_model::edit::without_node(&s.f.p, seq, n.0, n.1).map_err(|_| "grade.choose_nodes")?);
                        self.without = Some((s.f.p.clone(), n, p.clone()));
                        p
                    }
                };
                Ok(frame(p, false))
            }
        }
    }
    /// The frame on screen as the project has it, without what is previewed.
    pub fn want_before(s: &Session, seq: Id, f: &ViewerFrame) -> Want {
        Want::Frame { project: s.f.p.clone(), seq, t: f.t, w: f.tex.width(), h: f.tex.height(), only: None, ungraded: false, key: None, draft: false }
    }
    /// Key of the subject's node for the frame on screen.
    pub fn want_key(s: &Session, seq: Id, f: &ViewerFrame, key: (Id, Id)) -> Want {
        Want::Frame {
            project: s.f.p.clone(),
            seq,
            t: f.t,
            w: f.tex.width(),
            h: f.tex.height(),
            only: (key.0 != 0).then_some(key.0),
            ungraded: false,
            key: Some(key),
            draft: false,
        }
    }
}
/// The node whose key `H` shows: that of the subject, else the target's last one. None: the target has no grade.
pub fn key_node(s: &Session) -> Option<(Id, Id)> {
    let (owner, n) = s.target_node().filter(|n| n.1 != 0)?;
    let q = s.seq()?;
    // the timeline's own grade has no clip; the nodes of a group are part of what its clips show
    let clip = if owner == q.id {
        0
    } else if q.clip(owner).is_some() {
        owner
    } else {
        s.target_clip()?.id
    };
    Some((clip, n))
}
/// How a photo was lies at the left of the line, as it is at the right: as one reads.
fn before_first(s: &Session) -> bool {
    s.viewer.wipe.line() && s.viewer.reference == Reference::Ungraded && s.seq().is_some_and(|q| q.album)
}
/// Style of the comparison for the display shader.
pub fn mode(s: &Session, size: Vec2) -> Mode {
    let v = &s.viewer;
    match v.wipe {
        Wipe::Vertical | Wipe::Horizontal | Wipe::Diagonal => Mode::Wipe { at: [v.line.x, v.line.y], angle: v.line.angle + if before_first(s) { BEFORE } else { 0.0 }, soft: v.line.soft },
        Wipe::Mix => Mode::Mix { amount: v.mix },
        Wipe::Difference => Mode::Difference { gain: 1.0 },
        Wipe::SideBySide => Mode::SideBySide,
        // six fields across the picture, in device pixels of the picture's width
        Wipe::Grid => Mode::Checker { cell: (size.x / 6.0).max(8.0) },
    }
}
/// Words on the plates of the two sides.
pub fn names(s: &Session) -> (String, String) {
    if s.viewer.reference == Reference::Ungraded && s.seq().is_some_and(|q| q.album) {
        let (a, b) = (tr("viewer.after").text.to_string(), tr("viewer.before").text.to_string());
        return if before_first(s) { (b, a) } else { (a, b) };
    }
    let a = format!("A {}", tr("viewer.current").text);
    let b = match s.viewer.reference {
        Reference::Ungraded => tr("viewer.ungraded").text.to_string(),
        Reference::Still(id) => {
            let n = s.f.p.stills.iter().position(|x| x.id == id).map_or(0, |i| i + 1);
            let name = s.name(&Obj::Still(id));
            if name.is_empty() { format!("{} {n:02}", tr("viewer.still").text) } else { format!("{} {name}", tr("viewer.still").text) }
        }
        Reference::Node => {
            let n = s.target_node().map_or(String::new(), |(k, n)| s.name(&Obj::Node(k, n)));
            trf("viewer.without", &[("name", &n)])
        }
        Reference::Version(v) => {
            let name = s.target_clip().and_then(|c| pn_commands::tools::color::versions_of(&s.f.p, &c).get(v as usize).map(|g| g.name.clone())).unwrap_or_default();
            if name.is_empty() { format!("{} {}", tr("viewer.version").text, v + 1) } else { name }
        }
    };
    (a, format!("B {b}"))
}
/// Stills in gallery order, for `still.next` and `still.prev`.
pub fn cycle(s: &mut Session, dir: i64) {
    let ids: Vec<Id> = s.f.p.stills.iter().map(|x| x.id).collect();
    if ids.is_empty() {
        return;
    }
    let n = ids.len() as i64;
    let i = match s.viewer.reference {
        Reference::Still(id) => ids.iter().position(|x| *x == id).map_or(0, |i| i as i64 + dir),
        _ if dir > 0 => 0,
        _ => n - 1,
    };
    s.viewer.reference = Reference::Still(ids[i.rem_euclid(n) as usize]);
    s.toggles.compare = true;
}
