//! Parts that are kept by themselves (`pn_render::parts`): what a track, a clip, an effect or a node makes is rendered in the background like a whole picture
//! and kept in the same store; a picture that is not kept is drawn on what there is of its parts, so that what comes after them can be changed while it plays.
//! Nothing here is ever asked by a render.
use super::worker::NotMade;
use super::*;
use pn_render::parts::{Kept, Part, PartOf, Parts};
use std::collections::BTreeSet;

/// Frames of one part, and how many of them are there.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct PartStatus {
    #[serde(skip)]
    pub of: Option<PartOf>,
    pub frames: i64,
    pub kept: i64,
    /// Why some are not kept and will not be.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}
/// The files of a part: a node is in floats, which are two pictures in halves.
pub(super) fn files(of: PartOf, k: Key) -> Vec<Key> {
    match of {
        PartOf::Node(..) => vec![k, Key([k.0[0] ^ hash64(b"low", 0x6c), k.0[1] ^ hash64(b"low", 0x6d)])],
        _ => vec![k],
    }
}
pub(super) fn there(store: &Store, x: &Part) -> bool {
    files(x.of, x.key).iter().all(|k| store.touch(*k))
}
/// A kept part, read.
struct There {
    packed: Vec<Packed>,
}
impl std::fmt::Debug for There {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "kept, {} pictures", self.packed.len())
    }
}
impl Kept for There {
    fn tex(&self, cmd: &mut Cmd, q: &Queue) -> Result<Tex> {
        let t: Vec<Tex> = self.packed.iter().map(|p| p.unpack(cmd, q)).collect::<Result<_>>()?;
        match &t[..] {
            [one] => Ok(one.clone()),
            [hi, lo] => pack::whole(cmd, q, [hi, lo]),
            _ => bail!("a part of nothing"),
        }
    }
}
/// Whoever draws with parts.
struct Found {
    of: Arc<BTreeSet<PartOf>>,
    store: Arc<Store>,
    ram: Weak<Cache>,
    /// Only whether it is there.
    look: bool,
    n: AtomicU32,
}
impl std::fmt::Debug for Found {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        // (the same for every one: plans are compared by how they are written)
        f.write_str("parts")
    }
}
#[derive(Debug)]
struct Nothing;
impl Kept for Nothing {
    fn tex(&self, _: &mut Cmd, _: &Queue) -> Result<Tex> {
        bail!("a part that was only looked for")
    }
}
impl Parts for Found {
    fn wants(&self, of: PartOf) -> bool {
        self.of.contains(&of)
    }
    fn find(&self, part: Part) -> Option<Arc<dyn Kept>> {
        let c = self.ram.upgrade()?;
        let files = files(part.of, part.key);
        if !files.iter().all(|k| c.ram.has(*k) || self.store.has(*k)) {
            return None;
        }
        if self.look {
            self.n.fetch_add(1, Relaxed);
            return Some(Arc::new(Nothing));
        }
        let read = |k: Key| {
            c.ram.get(k).or_else(|| {
                let p = self.store.get(k, &gpu().background)?;
                c.ram.put(k, p.clone());
                Some(p)
            })
        };
        let packed = files.into_iter().map(read).collect::<Option<Vec<Packed>>>()?;
        self.n.fetch_add(1, Relaxed);
        Some(Arc::new(There { packed }))
    }
}
/// Whoever lists what the parts of a frame are.
#[derive(Default)]
struct Listing {
    of: Arc<BTreeSet<PartOf>>,
    found: Mutex<Vec<Part>>,
}
impl std::fmt::Debug for Listing {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("parts")
    }
}
impl Parts for Listing {
    fn wants(&self, of: PartOf) -> bool {
        self.of.contains(&of)
    }
    fn find(&self, part: Part) -> Option<Arc<dyn Kept>> {
        self.found.lock().push(part);
        None
    }
}
impl Cache {
    /// Parts of this timeline are kept.
    pub fn parts_of(&self, project: &str, seq: Id) -> Option<Arc<BTreeSet<PartOf>>> {
        if !self.parts.load(Acquire) {
            return None;
        }
        self.settings.lock().parts_of(project, seq).filter(|p| !p.is_empty()).map(|p| Arc::new(p.clone()))
    }
    fn drawn_with(self: &Arc<Self>, plan: &Plan, view: &ViewSettings, look: bool) -> Option<Plan> {
        if !self.parts.load(Acquire) || !Self::plain(view) || view.altered() || self.mode() == Mode::Off {
            return None;
        }
        let of = self.parts_of(&plan.project.uuid, plan.seq.id)?;
        let o = self.opts(&plan.seq);
        if o.w < view.w || o.h < view.h {
            return None;
        }
        let by = Arc::new(Found { of, store: self.store(), ram: Arc::downgrade(self), look, n: 0.into() });
        let o = RenderOpts { parts: Some(by.clone()), exact: false, live: plan.opts.live, target: plan.opts.target.clone(), ..o };
        let p = Plan::build(&plan.project, &plan.seq, plan.t, &o);
        (by.n.load(Relaxed) > 0).then_some(p)
    }
    /// The same moment, drawn on what is kept of its parts, at the size in which they are; None: nothing is.
    pub fn with_parts(self: &Arc<Self>, plan: &Plan, view: &ViewSettings) -> Option<Plan> {
        self.drawn_with(plan, view, false)
    }
    /// It would be drawn on parts alone: nothing of it has to be decoded.
    pub(super) fn parts_alone(self: &Arc<Self>, plan: &Plan, view: &ViewSettings) -> bool {
        self.drawn_with(plan, view, true).is_some_and(|p| p.all_needs().is_empty())
    }
    /// The parts of frames that are kept by themselves: (frame, part), every picture of each once (two can have the same: a track and the only clip of it).
    pub(super) fn parts_in(&self, p: &ProjectRef, seq: &SequenceRef, frames: std::ops::Range<i64>, stop: &dyn Fn() -> bool) -> Option<Vec<(i64, Part)>> {
        let Some(of) = self.parts_of(&p.uuid, seq.id) else { return Some(vec![]) };
        let list = Arc::new(Listing { of, found: Mutex::default() });
        let o = RenderOpts { parts: Some(list.clone()), ..self.opts(seq) };
        let mut seen = std::collections::HashSet::new();
        let mut out = vec![];
        for f in frames {
            if f % 64 == 0 && stop() {
                return None;
            }
            Plan::build(p, seq, seq.rate.from_frame(f), &o);
            out.extend(list.found.lock().drain(..).filter(|x| seen.insert((x.of, x.key))).map(|x| (f, x)));
        }
        Some(out)
    }
    /// How far the parts of a timeline are.
    pub fn parts_status(&self, seq: &SequenceRef) -> Vec<PartStatus> {
        let (p, store) = (self.doc.snapshot(), self.store());
        let list = self.parts_in(&p, seq, 0..seq.frame_count(), &|| false).unwrap_or_default();
        let failed = self.failed.lock().clone();
        self.counted(&p, seq, &list, &store, &failed)
    }
    pub(super) fn counted(&self, p: &Project, seq: &Sequence, list: &[(i64, Part)], store: &Store, failed: &HashMap<Key, String>) -> Vec<PartStatus> {
        let Some(of) = self.parts_of(&p.uuid, seq.id) else { return vec![] };
        of.iter()
            .map(|x| {
                let mine: Vec<&Part> = list.iter().map(|l| &l.1).filter(|l| l.of == *x).collect();
                let kept = mine.iter().filter(|l| files(l.of, l.key).iter().all(|k| store.has(*k))).count() as i64;
                let none = || match x {
                    PartOf::Node(c, _) if !self.keeps_nodes(&Arc::new(p.clone()), &Arc::new(seq.clone()), *c) => pn_render::parts::BEHIND.to_string(),
                    _ => "there is nothing of it that can be kept by itself".to_string(),
                };
                let why = mine.iter().find_map(|l| failed.get(&l.key).cloned()).or_else(|| mine.is_empty().then(none));
                PartStatus { of: Some(*x), frames: mine.len() as i64, kept, why }
            })
            .collect()
    }
    /// Nodes of the grade of a clip can be kept by themselves (`parts::BEHIND`).
    pub fn keeps_nodes(&self, p: &ProjectRef, seq: &SequenceRef, clip: Id) -> bool {
        let Some(start) = seq.clip(clip).map(|c| c.start) else { return false };
        Plan::build(p, seq, start, &self.opts(seq)).keeps_nodes(clip)
    }
    /// Renders a part and keeps it. True: it was not there yet.
    pub(super) fn press_part(&self, reader: &crate::frames::Reader, part: &Part, store: &Store, since: u32, stop: &dyn Fn() -> bool) -> Result<bool, NotMade> {
        let never = |e: AnyError| NotMade::Never(format!("{e:#}"));
        let Some(_inside) = self.gate.enter() else { return Err(NotMade::Cancelled) };
        if self.quit.load(Acquire) {
            return Err(NotMade::Cancelled);
        }
        let files = files(part.of, part.key);
        if files.iter().all(|k| store.there(*k)) {
            for k in files {
                store.touch(k);
            }
            return Ok(false);
        }
        // (files that had not rested when it was found may have since)
        if !part.rested && part.now() != Some((part.key, true)) {
            return Err(NotMade::Later);
        }
        reader.hint(&part.plan, 1, 4, part.plan.seq.rate);
        let set = reader.collect_until(&part.plan, Some(stop));
        if stop() {
            return Err(NotMade::Cancelled);
        }
        if let Some(x) = set.faults.first() {
            return Err(NotMade::Never(x.text.clone()));
        }
        let q = &gpu().background;
        let mut cmd = q.cmd("cache part");
        let (tex, info) = Renderer::global().part(&mut cmd, part, &reader.lookup(&set), q).map_err(never)?;
        if !info.final_() {
            return Err(NotMade::Never(info.warnings.first().cloned().unwrap_or_else(|| "not complete".into())));
        }
        cmd.commit().wait().map_err(never)?;
        // what it was made from is what it was made from all the time
        match part.now() {
            Some((k, true)) if k == part.key => {}
            _ => return Err(NotMade::Later),
        }
        let two = match part.of {
            PartOf::Node(..) => pack::halves(q, &tex).map_err(never)?.to_vec(),
            _ => vec![tex],
        };
        for (k, t) in files.iter().zip(&two) {
            let packed = pack::pack(q, t).map_err(never)?;
            match store.put(*k, &packed, since) {
                Ok(Ok(())) => {}
                Ok(Err(full)) => return Err(NotMade::Full(full)),
                Err(e) => return Err(never(e)),
            }
        }
        Ok(true)
    }
    /// Renders the parts of a stretch now, for a command.
    pub fn render_parts(&self, seq: &SequenceRef, frames: std::ops::Range<i64>, progress: &dyn Fn(i64, i64), keep_going: &dyn Fn() -> bool) -> Made {
        let (p, store, since) = (self.doc.snapshot(), self.store(), store::clock());
        store.look();
        let reader = self.frames.reader(pn_media::Priority::Background);
        let list = self.parts_in(&p, seq, frames, &|| !keep_going()).unwrap_or_default();
        let (mut m, n) = (Made::default(), list.len() as i64);
        for (_, part) in list {
            let mut tries = 0;
            loop {
                if !keep_going() || self.quit.load(Acquire) {
                    break;
                }
                let r = autorelease(|| self.press_part(&reader, &part, &store, since, &|| !keep_going() || self.quit.load(Acquire)));
                match r {
                    Ok(true) => {
                        m.made += 1;
                        store.own(&p.uuid, &p.name, &files(part.of, part.key))
                    }
                    Ok(false) => m.had += 1,
                    Err(NotMade::Later) if tries < 40 => {
                        tries += 1;
                        std::thread::sleep(Duration::from_millis(200));
                        continue;
                    }
                    Err(NotMade::Later) => {
                        m.failed += 1;
                        m.why.get_or_insert("a file it needs keeps changing".into());
                    }
                    Err(NotMade::Never(e)) => {
                        self.failed.lock().insert(part.key, e.clone());
                        m.failed += 1;
                        m.why.get_or_insert(e);
                    }
                    Err(NotMade::Full(x)) => m.full = Some(x),
                    Err(NotMade::Cancelled) => {}
                }
                break;
            }
            progress(m.done(), n);
            if m.full.is_some() || !keep_going() {
                break;
            }
        }
        self.touched.fetch_add(1, Relaxed);
        self.changed();
        self.wake();
        m
    }
    /// What is kept of these parts as they are now goes.
    pub fn forget_parts(&self, seq: &SequenceRef, of: &[PartOf]) -> store::Size {
        let (p, store) = (self.doc.snapshot(), self.store());
        let list = self.parts_in(&p, seq, 0..seq.frame_count(), &|| false).unwrap_or_default();
        // (what another one that stays is made of stays)
        let (go, stay): (Vec<Part>, Vec<Part>) = list.into_iter().map(|x| x.1).partition(|x| of.contains(&x.of));
        let stay: std::collections::HashSet<Key> = stay.iter().map(|x| x.key).collect();
        let s = store.forget(go.iter().filter(|x| !stay.contains(&x.key)).flat_map(|x| files(x.of, x.key)));
        self.ram.clear();
        self.touched.fetch_add(1, Relaxed);
        self.changed();
        s
    }
}
