//! Live previews of looks, effects, transitions, titles and generators (G-81): what the target would look like, made in the background by the
//! same commands that apply them, from the bounded picture cache. The target is followed when it rests: a drag or playback makes no work.
use super::apply;
use crate::objects::*;
use crate::session::Session;
use pn_base::*;
use pn_commands::Ctx;
use pn_engine::thumbs::{Prio, look_hash};
use pn_gpu::Tex;
use pn_model::*;
use pn_ui::prelude::Ui;
use serde_json::Value;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

type Id = pn_base::Id;
/// Makes a picture on a worker: the project, the timeline, the time, the clip to show alone.
pub type Make = Box<dyn FnOnce() -> Result<(ProjectRef, SequenceRef, Time, Option<Id>)> + Send>;
struct Base {
    seq: Id,
    clip: ClipRef,
    t: Time,
    key: u64,
}
#[derive(Clone)]
struct CutAt {
    seq: Id,
    clip: Id,
    edge: Edge,
    t: Time,
    key: u64,
}
#[derive(Default)]
pub struct Previews {
    base: Option<Base>,
    /// What the target will be when it rests.
    next: Option<(ClipRef, Time, f64)>,
    cut: Option<CutAt>,
    /// The state of the project, the playhead and what is selected that it was looked for with.
    cut_for: (u64, Time, Option<Obj>),
}
/// How long the target has to rest.
const REST: f64 = 0.25;
impl Previews {
    /// Once per frame while something with previews is shown.
    pub fn update(&mut self, ui: &mut Ui, s: &Session) {
        if s.f.playing || s.dragging() {
            return;
        }
        let Some(q) = s.seq() else {
            self.base = None;
            return;
        };
        let Some(c) = s.target_clip().filter(|c| s.is_video(c.id)) else { return };
        let t = if c.start <= s.f.t && s.f.t < c.end() { q.rate.snap_down(s.f.t).max(c.start) } else { q.rate.snap_down(c.start + c.dur / 3).max(c.start) };
        let media = s.f.p.read_by(&c);
        let look = media.map_or(0, |m| look_hash(&s.f.p, &m, c.grade.as_ref()));
        let mut h = StableHasher::default();
        (crate::number::number(&c), t.0, look, q.width, q.height).hash(&mut h);
        let key = h.finish();
        if self.base.as_ref().is_some_and(|b| b.key == key && b.seq == q.id) {
            self.next = None;
            return;
        }
        let now = ui.time();
        let rested = match &self.next {
            Some((n, nt, at)) if Arc::ptr_eq(n, &c) && *nt == t => now - at >= REST,
            _ => {
                self.next = Some((c.clone(), t, now));
                false
            }
        };
        if rested || self.base.is_none() {
            self.base = Some(Base { seq: q.id, clip: c, t, key });
            self.next = None;
        } else {
            ui.repaint_after(REST as f32 + 0.01);
        }
    }
    /// Cut that transitions are shown on.
    pub fn update_cut(&mut self, s: &Session) {
        let chosen = s.sel.lead.as_ref().or_else(|| s.sel.iter().last()).filter(|o| matches!(o, Obj::Cut(..) | Obj::Transition(..)));
        if s.f.playing || s.dragging() || (self.cut_for.0, self.cut_for.1, self.cut_for.2.as_ref()) == (s.f.rev, s.f.t, chosen) {
            return;
        }
        self.cut_for = (s.f.rev, s.f.t, chosen.cloned());
        self.cut = (|| {
            let q = s.seq()?;
            // with both sides: one that comes out of nothing is black on one half
            let (id, edge) = apply::example(s).or_else(|| apply::cut(s).filter(|c| s.is_video(c.0)))?;
            let c = q.clip(id)?;
            let t = if edge == Edge::Head { c.start } else { c.end() };
            // both sides are part of the picture
            let (track, i, _) = q.find(id)?;
            let other = if edge == Edge::Head { i.checked_sub(1).and_then(|k| track.clips.get(k)) } else { track.clips.get(i + 1) };
            let mut h = StableHasher::default();
            (crate::number::number(c), other.map_or(0, |o| crate::number::number(o)), edge.id(), q.id).hash(&mut h);
            Some(CutAt { seq: q.id, clip: id, edge, t, key: h.finish() })
        })();
    }
    /// Picture of an item `h` pixels high; `phase` 0..1 for transitions.
    pub fn picture(&self, s: &Session, o: &Obj, h: u32, phase: f32, prio: Prio) -> Option<Tex> {
        let mut name = match o {
            Obj::Preset(p) | Obj::Lut(p) => p.to_string(),
            o => s.addr(o),
        };
        if let Obj::Preset(p) = o {
            // one's own transition, title or generator looks like what it is made from
            let (base, own) = if p.starts_with("own:") { apply::resolve(p) } else { (p.to_string(), Default::default()) };
            if crate::plugs::blocked(&base).is_some() || of_openfx(&base) {
                return None;
            }
            // (another version of a template is another picture, and a plug-in that was changed)
            match base.split_once(':') {
                Some((_, k)) if k.starts_with(pn_model::plug::PLUG) => name = format!("{name}#{:x}", pn_model::plug::stamp_of(k)),
                Some(("fx", k)) if k.starts_with(TEMPLATE) => name = format!("{name}#{}", version_of(k)),
                _ => {}
            }
            match base.split_once(':')? {
                ("transition", k) => return self.transition(s, k, own, h, phase, prio),
                ("title", k) => return mini(s, stage(s, vec![title(k)?])?, &name, DUR / 2, h.max(405), prio),
                ("afx", _) | ("generator", "adjustment") => return None,
                ("generator", k) if graphic(k) => {
                    let p = generated(s, k)?;
                    let t = middle(&p);
                    return mini(s, p, &format!("{name}#{}", version_of(k)), t, if k.starts_with(TEMPLATE) { h.max(405) } else { h }, prio);
                }
                ("generator", k) => return mini(s, generated(s, k)?, &name, DUR / 2, h, prio),
                ("fx", k) if !crate::objects::picture_fx(k) || schemas::video_fx(k).is_none() && self.base.is_none() => return None,
                _ => {}
            }
        }
        let Some(b) = &self.base else { return self.without_timeline(s, o, &name, h, prio) };
        let (tool, mut args) = apply::command(s, o, &[b.clip.id]).ok()?;
        // a title or an adjustment is seen with what is under it
        let only = (b.clip.kind == ClipKind::Media).then_some(b.clip.id);
        // an effect is told from another one: alone on the picture without the grade, stronger than it comes
        let bare = if tool == "fx" { only } else { None };
        if let (Some(_), Some(x)) = (bare, args["type"].as_str().and_then(schemas::video_fx)) {
            if args["values"].is_null() {
                args["values"] = stronger(x);
            }
        }
        let name = if bare.is_some() { format!("{name}:{}", args["values"]) } else { name };
        draft(s, mix(b.key, &name), tool, args, b.seq, b.t, only, bare, h, prio)
    }
    /// The picture without an effect, for the rows of effects that stand: what it was before.
    pub fn before(&self, s: &Session, h: u32, prio: Prio) -> Option<Tex> {
        let b = self.base.as_ref()?;
        let (p, seq, t, clip, bare) = (s.f.p.clone(), b.seq, b.t, b.clip.id, b.clip.kind == ClipKind::Media);
        s.app.engine.thumbs.draft(mix(b.key, "before"), h, prio, move || {
            if !bare {
                let q = p.seq(seq).cloned().context("the timeline is gone")?;
                return Ok((p, q, t, None));
            }
            let mut x = (*p).clone();
            let c = x.clip_mut(seq, clip)?;
            c.grade = None;
            c.fx.clear();
            let p = Arc::new(x);
            let q = p.seq(seq).cloned().context("the timeline is gone")?;
            Ok((p, q, t, Some(clip)))
        })
    }
    /// A moment of something that moves (`tau`: seconds from its beginning), for the picture of its row: height and how it is made.
    pub fn moment(&self, s: &Session, o: &Obj, h: u32, tau: f64, course: &crate::moving::Course) -> Option<(u32, Make)> {
        let Obj::Preset(p) = o else { return None };
        let (base, own) = apply::resolve(p);
        let (kind, id) = base.split_once(':').filter(|_| !of_openfx(&base))?;
        let alone = |h: u32, c: Clip| -> Option<(u32, Make)> {
            let p = stage(s, vec![c])?;
            Some((h, Box::new(move || Ok((p.clone(), p.active().cloned().context("no timeline")?, Time::from_secs(tau), None)))))
        };
        match kind {
            "generator" if graphic(id) => {
                let p = generated(s, id)?;
                Some((h, Box::new(move || Ok((p.clone(), p.active().cloned().context("no timeline")?, Time::from_secs(tau), None)))))
            }
            "title" | "generator" => alone(if kind == "title" { h.max(405) } else { h }, crate::moving::alone(kind, id, &own)?),
            "transition" => {
                let phase = (tau / course.whole).clamp(0.0, 1.0);
                match &self.cut {
                    Some(c) => Some((h, self.on_cut(s, c, id, own, phase)?)),
                    None => {
                        let p = between(s, id)?;
                        let t = Time::from_secs(0.51 + phase * 0.98);
                        Some((h, Box::new(move || Ok((p.clone(), p.active().cloned().context("no timeline")?, t, None)))))
                    }
                }
            }
            "fx" => {
                let b = self.base.as_ref()?;
                let (tool, args) = apply::command(s, o, &[b.clip.id]).ok()?;
                let (app, seq, t, clip) = (s.app.clone(), b.seq, b.t, b.clip.id);
                let under = crate::moving::under(id);
                Some((
                    h,
                    Box::new(move || {
                        let (_, p) = app.draft_call(&Ctx { actor: "person", ..Ctx::none() }, tool, args)?;
                        let p = crate::moving::along(&p, seq, &[clip], t, tau, under).context("the clip is gone")?;
                        let q = p.seq(seq).cloned().context("the timeline is gone")?;
                        Ok((p, q, t, Some(clip)))
                    }),
                ))
            }
            _ => None,
        }
    }
    fn transition(&self, s: &Session, kind: &str, own: serde_json::Map<String, Value>, h: u32, phase: f32, prio: Prio) -> Option<Tex> {
        let name = match own.is_empty() {
            true if kind.starts_with(pn_model::plug::PLUG) => format!("transition:{kind}:{phase:.3}#{:x}", pn_model::plug::stamp_of(kind)),
            true if kind.starts_with(TEMPLATE) => format!("transition:{kind}:{phase:.3}#{}", version_of(kind)),
            true => format!("transition:{kind}:{phase:.3}"),
            false => format!("transition:{kind}:{phase:.3}:{}", Value::Object(own.clone())),
        };
        let Some(c) = &self.cut else {
            let p = between(s, kind)?;
            let t = Time::from_secs(1.0 + (phase as f64 - 0.5) * 0.98);
            return mini(s, p, &name, t, h, prio);
        };
        let make = self.on_cut(s, c, kind, own, phase as f64)?;
        s.app.engine.thumbs.draft(mix(c.key, &name), h, prio, make)
    }
    /// A transition on the cut that is shown, so far through it.
    fn on_cut(&self, s: &Session, c: &CutAt, kind: &str, own: serde_json::Map<String, Value>, phase: f64) -> Option<Make> {
        let (tool, mut args) = apply::transition(s, kind, Some((c.clip, c.edge)))?;
        if !own.is_empty() {
            args["values"] = Value::Object(own);
        }
        // the two clips of the cut and nothing that lies above them
        let (app, seq, clip, edge, cut) = (s.app.clone(), c.seq, c.clip, c.edge, c.t);
        Some(Box::new(move || {
            let (_, p) = app.draft_call(&Ctx { actor: "person", ..Ctx::none() }, tool, args)?;
            let mut p = (*p).clone();
            let q = p.seq_mut(seq)?;
            q.video.retain(|t| t.clips.iter().any(|c| c.id == clip));
            q.subs.clear();
            for t in &mut q.video {
                let t = Arc::make_mut(t);
                (t.muted, t.solo) = (false, false);
            }
            let p = Arc::new(p);
            let q = p.seq(seq).cloned().context("the timeline is gone")?;
            // all of it, wherever it lies on its cut and however long it is
            let x = q.find(clip).and_then(|(k, i, _)| crate::timeline::transition_at(&p, k, i, edge));
            let t = x.map_or(cut, |x| x.from + Time::from_secs((x.to - x.from).secs() * phase * 0.98));
            Ok((p, q, t, None))
        }))
    }
    /// A media item of the project stands in while there is no timeline.
    fn without_timeline(&self, s: &Session, o: &Obj, name: &str, h: u32, prio: Prio) -> Option<Tex> {
        let m = s.source_item().filter(|m| m.info.has_video()).or_else(|| s.f.p.media.values().find(|m| m.info.has_video() && !m.info.is_still()).cloned())?;
        let mut k = StableHasher::default();
        (name, m.path.as_str(), m.info.stamp(), look_hash(&s.f.p, &m, None), "stand-in").hash(&mut k);
        let (p, o) = (s.f.p.clone(), o.clone());
        let camera = if let Obj::Lut(x) = &o { apply::camera_lut(s, x).is_some() } else { false };
        s.app.engine.thumbs.draft(k.finish(), h, prio, move || {
            let mut m = (*m).clone();
            match &o {
                Obj::Lut(x) if camera => {
                    m.pipeline = ColorPipeline { mode: PipelineMode::Lut, lut: x.to_string(), lut_input: "auto".into(), ..m.pipeline };
                }
                Obj::Lut(x) => {
                    let mut pl = p.resolve_pipeline(None, Some(&m));
                    pl.look = x.to_string();
                    m.pipeline = pl;
                }
                _ => {}
            }
            let (proj, seq) = pn_engine::analysis::media_timeline(&p, &m, 0);
            let at = (m.info.duration / 8).min(Time::SECOND);
            let at = seq.rate.snap_down(at);
            let Obj::Preset(x) = &o else { return Ok((proj, seq, at, None)) };
            let (base, values) = super::apply::resolve(x);
            let kind = base.strip_prefix("fx:").context("not an effect")?;
            let mut draft = Effect::new(0, kind);
            if let Some(s) = schemas::video_fx(kind) {
                values.iter().for_each(|(k, v)| if let Some(v) = v.as_f64() { let _ = draft.params.set_f(s, k, v as f32); })
            }
            let (sid, mut q) = (seq.id, (*proj).clone());
            let id = q.new_id();
            let qs = q.seq_mut(sid)?;
            for tr in &mut qs.video {
                for c in &mut Arc::make_mut(tr).clips {
                    Arc::make_mut(c).fx.push(Effect { id, ..draft.clone() });
                }
            }
            let q = Arc::new(q);
            let seq = q.seq(sid).cloned().context("no timeline")?;
            Ok((q, seq, at, None))
        })
    }
}
/// Of an OpenFX plug-in there is no small picture: each would start a process with code of another maker in it (the viewer shows the one that is pointed at).
fn of_openfx(preset: &str) -> bool {
    preset.split_once(':').is_some_and(|p| p.1.starts_with(pn_model::plugins::OFX))
}
fn mix(key: u64, name: &str) -> u64 {
    hash64(name.as_bytes(), key)
}
#[allow(clippy::too_many_arguments)]
fn draft(s: &Session, key: u64, tool: &'static str, args: Value, seq: Id, t: Time, only: Option<Id>, bare: Option<Id>, h: u32, prio: Prio) -> Option<Tex> {
    let app = s.app.clone();
    s.app.engine.thumbs.draft(key, h, prio, move || {
        let (_, mut p) = app.draft_call(&Ctx { actor: "person", ..Ctx::none() }, tool, args)?;
        if let Some(id) = bare {
            let mut x = (*p).clone();
            let c = x.clip_mut(seq, id)?;
            c.grade = None;
            // the new one is the last
            let n = c.fx.len().saturating_sub(1);
            c.fx.drain(..n);
            p = Arc::new(x);
        }
        let q = p.seq(seq).cloned().context("the timeline is gone")?;
        Ok((p, q, t, only))
    })
}
/// Values at which an effect is recognised in a picture 36 pt high: a blur at the end of its slider, elsewhere four times the size of what is
/// measured in pixels and twice the strength.
fn stronger(s: &ParamSchema) -> Value {
    let mut m = serde_json::Map::new();
    for d in s.defs.iter().filter(|d| d.def[0] > 0.0 && d.ty == ParamType::Float && d.id != "mix") {
        let k = match d.unit {
            u if u.starts_with("px") => 4.0,
            "%" | "°" if d.id == "amount" => 2.0,
            _ => continue,
        };
        let top = d.smax.max(d.def[0]);
        m.insert(d.id.into(), Value::from(if s.category == "blur" { top } else { (d.def[0] * k).min(top) }));
    }
    if m.is_empty() { Value::Null } else { Value::Object(m) }
}
const DUR: Time = Time(FLICKS * 4);
fn stage(s: &Session, clips: Vec<Clip>) -> Option<ProjectRef> {
    let mut p = Project { color: s.f.p.color.clone(), ..Default::default() };
    let tid = p.new_id();
    let mut v = vec![];
    for mut c in clips {
        c.id = p.new_id();
        v.push(Arc::new(c));
    }
    let q = Sequence { rate: FrameRate::new(25, 1), width: 1920, height: 1080, video: vec![Arc::new(Track { id: tid, clips: v, ..Default::default() })], ..Default::default() };
    p.active_sequence = p.add_sequence(q);
    Some(Arc::new(p))
}
/// Something that is drawn as a composition: a graphic, a template.
fn graphic(k: &str) -> bool {
    pn_model::graphics::graphic(k).is_some() || k.starts_with(TEMPLATE)
}
/// How long a template is, for its picture at rest.
fn middle(p: &ProjectRef) -> Time {
    p.active().map_or(DUR, |q| q.duration()) / 2
}
/// How long what a template makes is.
pub fn template_length(k: &str) -> Time {
    made_of(k).map_or(DUR, |m| m.1.dur)
}
/// A graphic or a template, made once a version: every row asks for it in every pass, what moves thirty times a second. (A template is read from its file.)
fn made_of(k: &str) -> Option<(ProjectRef, Clip)> {
    type Made = std::collections::HashMap<String, (u32, ProjectRef, Clip)>;
    const MOST: usize = 128;
    thread_local!(static MADE: std::cell::RefCell<Made> = Default::default());
    let version = version_of(k);
    MADE.with_borrow_mut(|m| {
        if let Some(x) = m.get(k).filter(|x| x.0 == version) {
            return Some((x.1.clone(), x.2.clone()));
        }
        let mut p = Project::default();
        let c = pn_commands::tools::graphic(&mut p, k)?;
        if m.len() >= MOST {
            m.clear()
        }
        let p = Arc::new(p);
        m.insert(k.into(), (version, p.clone(), c.clone()));
        Some((p, c))
    })
}
/// Which version of a template the library has; 0: it is none.
fn version_of(k: &str) -> u32 {
    k.strip_prefix(TEMPLATE).and_then(|n| pn_commands::tools::templates().iter().find(|t| t.name == n).map(|t| t.version)).unwrap_or(0)
}
/// A generator or a graphic alone in a project, as long as it is placed.
fn generated(s: &Session, k: &str) -> Option<ProjectRef> {
    if !graphic(k) {
        return stage(s, vec![generator(k)?]);
    }
    let (made, c) = made_of(k)?;
    let mut p = (*stage(s, vec![c])?).clone();
    p.comps = made.comps.clone();
    p.next_id = p.next_id.max(made.next_id);
    Some(Arc::new(p))
}
pub fn title(k: &str) -> Option<Clip> {
    Some(Clip { kind: ClipKind::Title, gen_params: pn_render::titles::preset(k)?, dur: DUR, ..Default::default() })
}
pub fn generator(k: &str) -> Option<Clip> {
    Some(Clip { kind: ClipKind::Generator, generator: schemas::generator(k)?.id.into(), dur: DUR, ..Default::default() })
}
fn mini(s: &Session, p: ProjectRef, name: &str, t: Time, h: u32, prio: Prio) -> Option<Tex> {
    let key = mix(0x6d69_6e69, name);
    s.app.engine.thumbs.draft(key, h, prio, move || {
        let q = p.active().cloned().context("no timeline")?;
        Ok((p, q, t, None))
    })
}
/// Titles are small in the frame: the part of their picture that is shown (texture coordinates), 16:9.
pub fn closer(o: &Obj) -> Option<[f32; 4]> {
    let Obj::Preset(p) = o else { return None };
    let c = title(p.strip_prefix("title:")?)?;
    let b = pn_render::titles::measure_params(&c.gen_params, c.local_time(DUR / 2), 1920, 1080).outer;
    if b.w <= 1.0 || b.h <= 1.0 {
        return None;
    }
    let w = (b.w * 1.2).max(b.h * 1.2 * 16.0 / 9.0).clamp(320.0, 1920.0);
    let h = w * 9.0 / 16.0;
    let (x, y) = ((b.cx() - w * 0.5).clamp(0.0, 1920.0 - w), (b.cy() - h * 0.5).clamp(0.0, 1080.0 - h));
    Some([x / 1920.0, y / 1080.0, (x + w) / 1920.0, (y + h) / 1080.0])
}
/// Two pictures of the project and a transition between them, for when there is no cut to show; two colours where there are no pictures.
fn between(s: &Session, kind: &str) -> Option<ProjectRef> {
    let mut made = Project::default();
    let t = match kind.strip_prefix(TEMPLATE) {
        Some(n) => pn_commands::tools::template_transition(&mut made, n)?,
        None => Transition { kind: schemas::transition(kind)?.id.into(), dur: Time::SECOND, ..Default::default() },
    };
    let head = || Some(t.clone());
    let with = |p: ProjectRef| {
        let mut p = (*p).clone();
        p.next_id = p.next_id.max(made.next_id);
        p.comps = made.comps.clone();
        Arc::new(p)
    };
    let list: Vec<&Arc<MediaItem>> = s.f.p.media.values().filter(|m| m.info.has_video() && !m.offline && m.info.duration > Time::SECOND * 4).take(2).collect();
    if let (Some(a), Some(b)) = (list.first(), list.last()) {
        let clip = |m: &MediaItem, start: Time, share: i64| Clip {
            media: m.id,
            start,
            dur: Time::SECOND,
            src_in: m.info.video.first().map_or(Time::SECOND, |v| v.rate.snap_down(m.info.duration * share / 4).max(Time::SECOND)),
            ..Default::default()
        };
        let (x, mut y) = (clip(a, Time::ZERO, 1), clip(b, Time::SECOND, 2));
        y.head = head();
        let mut p = (*stage(s, vec![x, y])?).clone();
        for m in [a, b] {
            p.media.insert(m.id, (*m).clone());
        }
        return Some(with(Arc::new(p)));
    }
    let solid = |k: &str, rgb: [f32; 3], start: Time| {
        let mut c = generator(k)?;
        c.gen_params.set(schemas::generator(k)?, "color_a", [rgb[0], rgb[1], rgb[2], 1.0], None).ok()?;
        c.start = start;
        c.dur = Time::SECOND;
        Some(c)
    };
    let a = solid("gradient", [0.75, 0.62, 0.42], Time::ZERO)?;
    let mut b = solid("gradient", [0.2, 0.42, 0.62], Time::SECOND)?;
    b.head = head();
    stage(s, vec![a, b]).map(with)
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_commands::App;
    use pn_engine::Engine;
    use std::time::Duration;
    fn wait(f: impl Fn() -> Option<Tex>) -> Vec<u8> {
        for _ in 0..800 {
            if let Some(t) = f() {
                let q = &pn_gpu::gpu().background;
                let b = q.buffer(t.width() as usize * t.height() as usize * 4);
                let mut cmd = q.cmd("test");
                cmd.copy_to_buffer(&t, &b);
                cmd.commit().wait().unwrap();
                return b.read::<u8>(0, t.width() as usize * t.height() as usize * 4);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no picture");
    }
    /// A11: an opaque clip on an upper track does not hide the transition, and one transition does not look like another.
    #[test]
    fn transitions_are_seen_under_an_upper_track() {
        let mut p = Project::default();
        let solid = |p: &mut Project, rgb: [f32; 3], start: i64, dur: i64| {
            let s = schemas::generator("gradient").unwrap();
            let mut c = generator("gradient").unwrap();
            for k in ["color_a", "color_b"] {
                c.gen_params.set(s, k, [rgb[0], rgb[1], rgb[2], 1.0], None).unwrap();
            }
            (c.id, c.start, c.dur) = (p.new_id(), Time::SECOND * start, Time::SECOND * dur);
            Arc::new(c)
        };
        let v1 = vec![solid(&mut p, [0.7, 0.1, 0.1], 0, 2), solid(&mut p, [0.1, 0.1, 0.7], 2, 2)];
        let v2 = vec![solid(&mut p, [0.4, 0.4, 0.4], 0, 4)];
        let track = |p: &mut Project, clips| Arc::new(Track { id: p.new_id(), clips, target: true, ..Default::default() });
        let video = vec![track(&mut p, v1), track(&mut p, v2)];
        let cut = video[0].clips[1].id;
        p.active_sequence = p.add_sequence(Sequence { width: 1920, height: 1080, rate: FrameRate::new(25, 1), video, ..Default::default() });
        let mut s = Session::new(App::new(Engine::with(Document::new(p))));
        s.sel.replace(Obj::Cut(cut, Edge::Head));
        s.begin_frame();
        let mut pv = Previews::default();
        pv.update_cut(&s);
        assert!(pv.cut.is_some());
        let pic = |k: &str, phase: f32| wait(|| pv.transition(&s, k, Default::default(), 72, phase, Prio::Pointer));
        let (a, b) = (pic("cross_dissolve", 0.45), pic("wipe", 0.45));
        assert_ne!(a, b);
        assert_ne!(a, pic("cross_dissolve", 0.1), "it moves");
        // the outgoing side is there, not black: at the beginning it is the red clip, at the end the blue one
        let (first, last) = (pic("wipe", 0.02), pic("wipe", 0.98));
        let at = |v: &[u8], k: usize| u32::from_le_bytes(v[k..k + 4].try_into().unwrap());
        let red = |x: u32| (x >> 20 & 1023) > 400 && (x & 1023) < 300;
        let blue = |x: u32| (x & 1023) > 400 && (x >> 20 & 1023) < 300;
        let mid = first.len() / 2 + 72 * 4;
        assert!(red(at(&first, mid)) && blue(at(&last, mid)), "{:x} {:x}", at(&first, mid), at(&last, mid));
        // an open end is selected: what a transition looks like is still shown between two pictures
        s.sel.replace(Obj::Cut(cut, Edge::Tail));
        s.begin_frame();
        let mut pv = Previews::default();
        pv.update_cut(&s);
        assert_eq!(pv.cut.as_ref().map(|c| (c.clip, c.edge.id())), Some((cut, "head")));
    }
    /// Effects are shown strongly enough to be told apart.
    #[test]
    fn the_blurs_are_stronger_than_they_come() {
        for (k, id) in [("gaussian_blur", "radius"), ("directional_blur", "length"), ("zoom_blur", "amount")] {
            let s = schemas::video_fx(k).unwrap();
            let d = s.defs.iter().find(|d| d.id == id).unwrap();
            let v = stronger(s)[id].as_f64().unwrap_or(0.0) as f32;
            assert!(v >= d.def[0] * 2.0 - 0.01 && v <= d.smax, "{k} {v}");
        }
        assert!(stronger(schemas::video_fx("gaussian_blur").unwrap()).get("mix").is_none());
    }
}
