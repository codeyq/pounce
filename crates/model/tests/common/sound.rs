//! What holds for every project that was opened, written from the rules in docs/PROJECT_FORMAT.md and not from the product's code.
#![allow(dead_code)]
use pn_base::*;
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const FAR: i64 = i64::MAX / 4;
const END: i64 = 3_600_000 * FLICKS;
const NAME: usize = 4096;
const TEXT: usize = 1 << 20;

pub struct Check { pub out: Vec<String>, ids: HashMap<Id, String>, newer: bool }
impl Check {
    fn bad(&mut self, cond: bool, what: impl FnOnce() -> String) { if cond && self.out.len() < 20 { self.out.push(what()) } }
    fn claim(&mut self, id: Id, next: Id, what: String) {
        self.bad(id == 0 || id >= next, || format!("{what} has id {id}, next_id is {next}"));
        if let Some(o) = self.ids.insert(id, what.clone()) { self.bad(true, || format!("id {id} is used by {o} and {what}")) }
    }
    fn name(&mut self, s: &str, what: &str) { self.bad(s.len() > NAME, || format!("{what}: {} bytes", s.len())) }
    fn text(&mut self, s: &str, what: &str) { self.bad(s.len() > TEXT, || format!("{what}: {} bytes", s.len())) }
    fn within(&mut self, x: f64, lo: f64, hi: f64, what: &str) { self.bad(!(lo..=hi).contains(&x), || format!("{what} is {x}")) }
    fn time(&mut self, t: Time, lo: i64, hi: i64, what: &str) { self.bad(!(lo..=hi).contains(&t.0), || format!("{what} is at {}", t.0)) }
    fn marks(&mut self, a: Option<Time>, b: Option<Time>, what: &str) {
        for t in [a, b].into_iter().flatten() { self.time(t, 0, FAR, what) }
        if let (Some(a), Some(b)) = (a, b) { self.bad(b <= a, || format!("{what}: out {} is not after in {}", b.0, a.0)) }
    }
    fn pipeline(&mut self, p: &ColorPipeline, what: &str) {
        // (that of a recording may be done further than all of it)
        let [lo, hi] = pn_model::limits::LOOKS.map(f64::from);
        self.within(p.lut_mix as f64, lo, hi, what);
        self.within(p.look_mix as f64, lo, hi, what);
        for s in [&p.lut, &p.lut_input, &p.lut_output, &p.look] { self.name(s, what) }
    }
    fn params(&mut self, p: &ParamSet, s: Option<&ParamSchema>, what: &str) {
        for v in p.iter() {
            let me = format!("{what}: {}", v.id);
            if let Some(t) = &v.text { self.text(t, &me) }
            if let Some(k) = &v.keys {
                self.bad(k.windows(2).any(|w| w[0].t >= w[1].t), || format!("{me}: keyframes are not in order"));
                for k in k.iter() { self.time(k.t, -FAR, FAR, &me) }
            }
            // the limits of a newer version are not known
            let Some(d) = s.filter(|_| !self.newer).and_then(|s| s.defs.iter().find(|d| *d.id == *v.id)) else { continue };
            self.bad((d.ty == ParamType::Str) != v.text.is_some() && !(d.ty == ParamType::Str && v.keys.is_none() && v.text.is_none() && v.comps == 0), || format!("{me}: another kind of value"));
            if d.ty == ParamType::Str { continue }
            self.bad(v.comps as usize > d.ty.comps(), || format!("{me}: {} numbers", v.comps));
            let all: Vec<[f32; 4]> = v.keys.as_ref().map_or(vec![v.v], |k| k.iter().map(|k| k.v).collect());
            for x in all.iter().flat_map(|x| &x[..(v.comps as usize).clamp(1, 4)]) {
                self.within(*x as f64, d.min as f64, d.max as f64, &me);
                self.bad(matches!(d.ty, ParamType::Choice | ParamType::Int | ParamType::Bool) && x.fract() != 0.0, || format!("{me}: {x} is no whole number"));
            }
        }
    }
    fn effects(&mut self, l: &[Effect], next: Id, schema: fn(&str) -> Option<&'static ParamSchema>, what: &str) {
        for e in l {
            self.claim(e.id, next, format!("effect of {what}"));
            self.name(&e.kind, what);
            self.params(&e.params, schema(&e.kind), &format!("effect '{}' of {what}", e.kind.chars().take(20).collect::<String>()));
        }
    }
    fn grade(&mut self, g: &Grade, next: Id, own: bool, what: &str) {
        self.name(&g.name, what);
        self.pipeline(&g.pipeline, what);
        let mut here = BTreeSet::new();
        for n in &g.nodes {
            if own { self.claim(n.id, next, format!("node of {what}")) }
            self.bad(n.id == 0 || n.id >= next || !here.insert(n.id), || format!("{what}: node id {}", n.id));
            let most = match n.kind { NodeType::Parallel | NodeType::Layer => 32, NodeType::Combiner => 3, _ => 1 };
            self.bad(n.inputs.len() > most, || format!("{what}: node {} has {} inputs", n.id, n.inputs.len()));
            for s in [&n.label, &n.lut, &n.fx] { self.name(s, what) }
            self.within(n.lut_mix as f64, 0.0, 1.0, what);
            n.pos.iter().for_each(|x| self.within(*x as f64, -1e6, 1e6, what));
            for k in CURVE_KINDS {
                let c = n.curves.get(k);
                self.bad(c.windows(2).any(|w| w[0][0] > w[1][0]), || format!("{what}: a curve is not in order"));
                c.iter().flatten().for_each(|x| self.within(*x as f64, -1000.0, 1000.0, what));
            }
            self.params(&n.params, Some(n.schema()), &format!("node {} of {what}", n.id));
            let mut windows = BTreeSet::new();
            for w in &n.windows {
                if own { self.claim(w.id, next, format!("window of {what}")) }
                self.bad(w.id == 0 || w.id >= next || !windows.insert(w.id), || format!("{what}: window id {}", w.id));
                if w.kind == WindowType::Unknown { continue }
                self.name(&w.name, what);
                w.points.iter().flatten().for_each(|x| self.within(*x as f64, -1000.0, 1000.0, what));
                self.params(&w.params, Some(schemas::window()), what);
                if let Some(o) = &w.outline {
                    self.bad(o.size > 16384 || o.first < 0 || o.last < o.first - 1 || o.last > 1_000_000_000_000 || !(0..=1_000_000_000_000).contains(&o.frame), || format!("{what}: outline {o:?}"));
                    o.at.iter().flatten().for_each(|x| self.within(*x as f64, -10.0, 10.0, what));
                }
            }
        }
        for id in g.nodes.iter().flat_map(|n| n.inputs.iter().chain([&n.key_in])).chain([&g.output]) {
            self.bad(*id != 0 && !here.contains(id), || format!("{what}: connected to missing node {id}"));
        }
        // take away what reads nothing that is left: a circle stays
        let mut left: BTreeMap<Id, BTreeSet<Id>> = g.nodes.iter().map(|n| (n.id, n.inputs.iter().chain([&n.key_in]).copied().filter(|i| *i != 0).collect())).collect();
        let mut readers: HashMap<Id, Vec<Id>> = HashMap::new();
        for (id, from) in &left { from.iter().for_each(|f| readers.entry(*f).or_default().push(*id)) }
        let mut free: Vec<Id> = left.iter().filter(|x| x.1.is_empty()).map(|x| *x.0).collect();
        while let Some(id) = free.pop() {
            left.remove(&id);
            for r in readers.remove(&id).unwrap_or_default() {
                if let Some(f) = left.get_mut(&r) { f.remove(&id); if f.is_empty() { free.push(r) } }
            }
        }
        self.bad(!left.is_empty(), || format!("{what}: the graph has a circle"));
    }
    fn graph(&mut self, g: &Comp, next: Id, what: &str, deep: usize, all: &mut BTreeSet<Id>, count: &mut usize) {
        self.bad(deep > 8, || format!("{what}: groups {deep} deep"));
        let here: BTreeSet<Id> = g.nodes.iter().map(|n| n.id).collect();
        for n in &g.nodes {
            *count += 1;
            self.bad(n.id == 0 || n.id >= next || !all.insert(n.id), || format!("{what}: node id {}", n.id));
            for s in [&n.label, &n.lut, &n.kind] { self.name(s, what) }
            self.within(n.lut_mix as f64, 0.0, 1.0, what);
            self.time(n.src_in, -FAR, FAR, what);
            n.pos.iter().for_each(|x| self.within(*x as f64, -1e6, 1e6, what));
            self.params(&n.params, n.schema(), &format!("node {} of {what}", n.id));
            self.bad(n.inputs.iter().any(|i| *i != 0 && !here.contains(i)), || format!("{what}: node {} reads a missing node", n.id));
            if let Some(i) = &n.inner { self.graph(i, next, what, deep + 1, all, count) }
        }
        self.bad(g.output != 0 && !here.contains(&g.output), || format!("{what}: missing output"));
        let mut names = BTreeSet::new();
        self.bad(g.published.iter().any(|x| x.id.is_empty() || !names.insert(&x.id)), || format!("{what}: published twice"));
        // take away what reads nothing that is left: a circle stays
        let mut left: BTreeMap<Id, BTreeSet<Id>> = g.nodes.iter().map(|n| (n.id, n.inputs.iter().copied().filter(|i| *i != 0).collect())).collect();
        while let Some(id) = left.iter().find(|x| x.1.is_empty()).map(|x| *x.0) {
            left.remove(&id);
            left.values_mut().for_each(|f| { f.remove(&id); });
        }
        self.bad(!left.is_empty(), || format!("{what}: the graph has a circle"));
    }
    fn mixer(&mut self, s: &Sequence, next: Id, what: &str) {
        for b in &s.buses {
            self.claim(b.id, next, format!("bus of {what}"));
            self.name(&b.name, what);
            self.params(&b.audio, Some(schemas::track_audio()), what);
            self.effects(&b.afx, next, schemas::audio_fx, what);
        }
        for v in &s.vcas { self.claim(v.id, next, format!("group of {what}")); self.params(&v.params, Some(schemas::vca()), what) }
        let there = |id: Id| s.buses.iter().any(|b| b.id == id);
        for (who, f) in s.audio.iter().map(|t| (t.id, &t.feed)).chain(s.buses.iter().map(|b| (b.id, &b.feed))) {
            self.bad(f.out != 0 && !there(f.out), || format!("{what}: {who} goes to missing {}", f.out));
            self.bad(f.vca != 0 && !s.vcas.iter().any(|v| v.id == f.vca), || format!("{what}: {who} is in a missing group"));
            for x in &f.sends { self.claim(x.id, next, format!("send of {what}")); self.bad(!there(x.bus), || format!("{what}: {who} sends to missing {}", x.bus)) }
        }
        let mut left: BTreeMap<Id, BTreeSet<Id>> = s.buses.iter().map(|b| (b.id, b.feed.sends.iter().map(|x| x.bus).chain([b.feed.out]).filter(|i| *i != 0).collect())).collect();
        while let Some(id) = left.iter().find(|x| x.1.is_empty()).map(|x| *x.0) {
            left.remove(&id);
            left.values_mut().for_each(|f| { f.remove(&id); });
        }
        self.bad(!left.is_empty(), || format!("{what}: a bus feeds itself"));
    }
    fn markers(&mut self, l: &[Marker], lo: i64, next: Id, what: &str) {
        for m in l {
            self.claim(m.id, next, format!("marker of {what}"));
            self.time(m.t, lo, FAR, what);
            self.time(m.dur, 0, FAR, what);
            self.name(&m.name, what);
            self.text(&m.note, what);
        }
    }
    fn media(&mut self, m: &MediaItem) {
        let what = format!("media {}", m.id);
        self.bad(m.limit.is_some_and(|l| l[0].0 < 0 || l[0] >= l[1]), || format!("{what}: limit {:?}", m.limit));
        for (i, t) in m.transcripts.iter().enumerate() {
            self.bad(m.transcripts[..i].iter().any(|o| (o.stream, &o.language) == (t.stream, &t.language)), || format!("{what}: two transcripts in a language"));
            self.bad(t.words.iter().any(|w| w.start.0 < 0 || w.end <= w.start || w.text.trim().is_empty()) || t.words.windows(2).any(|w| w[1].start < w[0].end), || format!("{what}: words"));
        }
        for (i, t) in m.seen.iter().enumerate() {
            self.bad(m.seen[..i].iter().any(|o| o.kind == t.kind), || format!("{what}: two lists of what is seen of a kind"));
            let out = |p: &seen::Place| p.at.iter().any(|x| !(0.0..=1.0).contains(x)) || p.at[0] + p.at[2] > 1.001 || p.at[1] + p.at[3] > 1.001;
            self.bad(t.sights.iter().any(|s| s.from.0 < 0 || s.to <= s.from || s.text.trim().is_empty() || s.places.is_empty() || s.places.iter().any(out)), || format!("{what}: sights"));
        }
        for s in [&m.name, &m.path, &m.proxy_path, &m.color_space_override, &m.info.container, &m.info.reel, &m.info.color_space] { self.name(s, &what) }
        m.keywords.iter().for_each(|s| self.name(s, &what));
        self.text(&m.notes, &what);
        self.text(&m.info.color_reason, &what);
        m.info.meta.values().for_each(|v| self.text(v, &what));
        self.pipeline(&m.pipeline, &what);
        self.bad(!(-1..=5).contains(&m.rating), || format!("{what}: rating {}", m.rating));
        self.within(m.exposure as f64, -100.0, 100.0, &what);
        self.within(m.order, -1e15, 1e15, &what);
        self.marks(m.mark_in, m.mark_out, &what);
        let i = &m.info;
        self.time(i.duration, 0, FAR, &what);
        self.within(i.color_confidence as f64, 0.0, 1.0, &what);
        self.bad(!(-1..=1).contains(&i.range_hint), || format!("{what}: range {}", i.range_hint));
        self.bad(i.start_tc.is_some_and(|t| t.abs() > 1_000_000_000_000), || format!("{what}: first timecode {:?}", i.start_tc));
        self.bad(i.video.len() > 256 || i.audio.len() > 256, || format!("{what}: streams"));
        for v in &i.video {
            self.bad([v.width, v.height, v.coded_w, v.coded_h].iter().any(|x| *x > 65536), || format!("{what}: {}x{}", v.width, v.height));
            self.within(v.par, 0.0, 1000.0, &what);
            self.bad(![0, 90, 180, 270].contains(&v.rotation), || format!("{what}: turned by {}", v.rotation));
            self.bad(v.rate.num <= 0 || v.rate.den <= 0, || format!("{what}: rate"));
            self.within(v.rate.fps(), 0.001, 100_000.0, &what);
            self.bad(!(0..=1_000_000_000_000).contains(&v.frames), || format!("{what}: {} frames", v.frames));
            self.time(v.duration, 0, FAR, &what);
            self.bad(v.bit_depth > 64, || format!("{what}: {} bits", v.bit_depth));
            self.within(v.bitrate, 0.0, 1e15, &what);
            for x in [v.tags.max_cll, v.tags.max_fall, v.tags.master_max, v.tags.master_min] { self.within(x as f64, 0.0, 1e6, &what) }
        }
        for a in &i.audio {
            self.bad(a.sample_rate > 12_288_000 || a.channels > 1024 || a.bit_depth > 64, || format!("{what}: sound {a:?}"));
            self.time(a.duration, 0, FAR, &what);
            self.time(a.start, -FAR, FAR, &what);
        }
    }
    fn job(&mut self, j: &RenderJob) {
        for s in [&j.name, &j.preset, &j.renamed] { self.name(s, "job") }
        self.marks(j.mark_in, j.mark_out, "job");
        self.params(&j.params, Some(schemas::job()), "job");
    }
    fn clip(&mut self, p: &Project, s: &Sequence, t: &Track, c: &Clip, what: &str) {
        let next = p.next_id;
        self.claim(c.id, next, what.into());
        for x in [&c.name, &c.generator] { self.name(x, what) }
        self.text(&c.note, what);
        self.bad(c.dur.0 <= 0 || c.start.0 < 0 || c.start.0.checked_add(c.dur.0).is_none_or(|e| e > END), || format!("{what}: {} + {}", c.start.0, c.dur.0));
        if t.kind != TrackKind::Audio {
            for x in [c.start, c.end()] { self.bad(s.rate.snap(x) != x, || format!("{what}: {} is between two frames", x.0)) }
        }
        self.within(c.speed, 0.01, 100.0, what);
        self.bad(c.runs.len() > 1000 || c.runs.iter().any(|r| r.from >= r.to || r.size.is_some_and(|s| !(0.05..=20.0).contains(&s)) || r.weight.is_some_and(|w| !(100.0..=900.0).contains(&w))), || format!("{what}: runs"));
        self.bad(c.take as usize >= c.takes.len().max(1), || format!("{what}: take {}", c.take));
        for t in &c.takes {
            self.within(t.speed, 0.01, 100.0, what);
            self.time(t.src_in, 0, FAR, what);
            self.time(t.dur, 0, FAR, what);
            self.bad(t.remap.windows(2).any(|w| w[0].t >= w[1].t), || format!("{what}: ramp of a take"));
        }
        self.bad(c.kind == ClipKind::Comp && !p.comps.contains_key(&c.comp), || format!("{what}: missing composition {}", c.comp));
        self.bad(c.fx.iter().any(|f| f.kind == "comp" && !p.comps.contains_key(&f.comp)), || format!("{what}: an effect's composition is missing"));
        self.time(c.src_in, 0, FAR, what);
        self.time(c.key_origin, -FAR, FAR, what);
        self.bad(c.remap.windows(2).any(|w| w[0].t >= w[1].t), || format!("{what}: ramp is not in order"));
        for r in &c.remap { self.time(r.t, -FAR, FAR, what); self.time(r.src, 0, FAR, what) }
        self.bad(c.fade_in.0 < 0 || c.fade_out.0 < 0 || c.fade_in.0 + c.fade_out.0 > c.dur.0, || format!("{what}: fades {} {}", c.fade_in.0, c.fade_out.0));
        for (x, limit) in [(&c.head, true), (&c.tail, true)] {
            let Some(x) = x else { continue };
            self.bad(x.dur.0 <= 0 || x.dur.0 > END || !(0.0..=1.0).contains(&x.align) || !limit, || format!("{what}: transition {} {}", x.dur.0, x.align));
            self.params(&x.params, schemas::transition(&x.kind), what);
        }
        self.markers(&c.markers, -FAR, next, what);
        match c.kind {
            ClipKind::Media => self.bad(!p.media.contains_key(&c.media), || format!("{what}: media {} is missing", c.media)),
            ClipKind::Compound | ClipKind::Multicam => {
                let q = p.sequences.get(&c.sequence);
                self.bad(q.is_none(), || format!("{what}: timeline {} is missing", c.sequence));
                let n = q.map_or(0, |q| if t.kind == TrackKind::Audio { q.audio.len() } else { q.video.len() });
                self.bad(c.kind == ClipKind::Multicam && c.angle as usize >= n.max(1), || format!("{what}: angle {}", c.angle));
            }
            _ => {}
        }
        self.bad(c.group != 0 && !p.groups.iter().any(|g| g.id == c.group), || format!("{what}: group {}", c.group));
        self.bad(c.link >= next, || format!("{what}: link {}", c.link));
        self.params(&c.video, Some(schemas::clip_video()), what);
        self.params(&c.audio, Some(schemas::clip_audio()), what);
        self.params(&c.gen_params, if c.kind == ClipKind::Title { Some(schemas::title()) } else { schemas::generator(&c.generator) }, what);
        self.effects(&c.fx, next, schemas::video_fx, what);
        self.effects(&c.afx, next, schemas::audio_fx, what);
        if let Some(g) = &c.grade { self.grade(g, next, true, what) }
        for g in &c.versions { self.grade(g, next, false, what) }
        if let Some(x) = &c.stabilization {
            self.bad(x.first < 0 || x.last < x.first || x.last > 1_000_000_000_000, || format!("{what}: stabilisation {}..{}", x.first, x.last));
            self.within(x.smooth, 0.0, 1000.0, what);
            self.within(x.max_zoom, 1.0, 10.0, what);
            if let StabReadout::Ms(v) = x.readout { self.within(v, 0.0, 1000.0, what) }
        }
    }
}
/// Everything that does not hold; empty = the project is sound.
pub fn sound(p: &Project) -> Vec<String> {
    let mut c = Check { out: vec![], ids: HashMap::new(), newer: p.minor > FORMAT_MINOR };
    let next = p.next_id;
    c.bad(next > 1 << 53, || format!("next_id {next}"));
    c.bad(!p.uuid.is_empty() && !(p.uuid.len() >= 8 && p.uuid.len() <= 64 && p.uuid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')), || format!("uuid '{}'", p.uuid));
    c.name(&p.name, "project");
    c.text(&p.notes, "project");
    let size = |w: u32, h: u32| [w, h].iter().all(|x| (16..=16384).contains(x) && x % 2 == 0);
    let rate = |r: FrameRate| r.num > 0 && r.den > 0 && (1.0..=1000.0).contains(&r.fps()) && (FLICKS as i128 * r.den as i128) % r.num as i128 == 0;
    c.bad(!size(p.default_w, p.default_h) || !rate(p.default_rate) || !(8000..=768_000).contains(&p.default_sample_rate), || "defaults".into());
    c.within(p.color.peak_nits as f64, 1.0, 10_000.0, "peak");
    c.within(p.color.paper_white as f64, 1.0, 10_000.0, "white");
    c.pipeline(&p.color.defaults, "project");
    p.camera_rules.iter().for_each(|r| c.pipeline(&r.pipeline, "camera rule"));
    c.job(&p.draft);
    for (k, m) in &p.media {
        c.claim(*k, next, format!("media '{}'", m.name));
        c.bad(m.id != *k, || format!("media {k} says it is {}", m.id));
        c.bad(m.bin != 0 && !p.bins.iter().any(|b| b.id == m.bin), || format!("media {k} is in missing bin {}", m.bin));
        c.media(m);
    }
    for b in &p.bins { c.claim(b.id, next, format!("bin '{}'", b.name)); c.name(&b.name, "bin"); c.text(&b.query, "bin") }
    let up: HashMap<Id, Id> = p.bins.iter().map(|b| (b.id, b.parent)).collect();
    let mut ends: HashMap<Id, bool> = HashMap::from([(0, true)]);
    for b in &p.bins {
        let (mut at, mut way) = (b.id, vec![]);
        while !ends.contains_key(&at) && up.contains_key(&at) { ends.insert(at, false); way.push(at); at = up[&at] }
        let good = ends.get(&at).copied().unwrap_or(false);
        for w in way { ends.insert(w, good); }
        c.bad(!good, || format!("bin {} has no way out", b.id));
    }
    c.bad(p.groups.len() > 2000, || "groups".into());
    for g in &p.groups { c.claim(g.id, next, "group".into()); g.pre.iter().chain(&g.post).for_each(|x| c.grade(x, next, false, "group")) }
    for s in &p.stills { c.claim(s.id, next, "still".into()); c.grade(&s.grade, next, false, "still"); c.time(s.time, -FAR, FAR, "still") }
    for j in &p.queue { c.claim(j.id, next, "job".into()); c.job(j) }
    c.bad(if p.sequences.is_empty() { p.active_sequence != 0 } else { !p.sequences.contains_key(&p.active_sequence) }, || format!("active {}", p.active_sequence));
    for (k, g) in &p.comps {
        let what = format!("composition {k}");
        c.claim(*k, next, what.clone());
        c.bad(g.id != *k, || format!("{what} says it is {}", g.id));
        c.bad(g.bin != 0 && !p.bins.iter().any(|b| b.id == g.bin), || format!("{what} is in missing bin"));
        c.name(&g.name, &what);
        for t in [g.duration, g.intro, g.outro] { c.time(t, 0, FAR, &what) }
        let (mut all, mut count) = (BTreeSet::new(), 0);
        c.graph(g, next, &what, 0, &mut all, &mut count);
        c.bad(count > 512, || format!("{what}: {count} nodes"));
    }
    let mut linked: HashMap<Id, Id> = HashMap::new();
    for (k, s) in &p.sequences {
        let what = format!("timeline {k}");
        c.claim(*k, next, what.clone());
        c.bad(s.id != *k, || format!("{what} says it is {}", s.id));
        c.name(&s.name, &what);
        c.bad(!rate(s.rate) || !size(s.width, s.height) || !(8000..=768_000).contains(&s.sample_rate), || format!("{what}: {}x{} {}/{} {}", s.width, s.height, s.rate.num, s.rate.den, s.sample_rate));
        c.bad(s.bin != 0 && !p.bins.iter().any(|b| b.id == s.bin), || format!("{what} is in missing bin"));
        c.time(s.start_tc, -FAR, FAR, &what);
        c.marks(s.mark_in, s.mark_out, &what);
        c.markers(&s.markers, 0, next, &what);
        c.bad(s.markers.windows(2).any(|w| w[0].t > w[1].t), || format!("{what}: markers are not in order"));
        if let Some(g) = &s.grade { c.grade(g, next, false, &what) }
        c.params(&s.master, Some(schemas::track_audio()), &what);
        c.effects(&s.master_fx, next, schemas::audio_fx, &what);
        c.mixer(s, next, &what);
        for x in &s.comments { c.time(x.t, 0, FAR, &what); c.time(x.dur, 0, FAR, &what) }
        let mut members: BTreeMap<Id, (usize, bool)> = BTreeMap::new();
        for (kind, list) in [(TrackKind::Video, &s.video), (TrackKind::Audio, &s.audio), (TrackKind::Subtitle, &s.subs)] {
            c.bad(list.len() > 1000, || format!("{what}: {} tracks", list.len()));
            for t in list {
                let at = format!("track {} of {what}", t.id);
                c.claim(t.id, next, at.clone());
                c.bad(t.kind != kind, || format!("{at}: {:?} in {kind:?}", t.kind));
                c.name(&t.name, &at);
                c.within(t.height as f64, 0.0, 10_000.0, &at);
                c.params(&t.audio, Some(schemas::track_audio()), &at);
                c.params(&t.style, Some(schemas::title()), &at);
                c.effects(&t.afx, next, schemas::audio_fx, &at);
                c.bad(t.clips.windows(2).any(|w| w[0].end() > w[1].start), || format!("{at}: clips overlap or are not in order"));
                for x in &t.clips {
                    c.clip(p, s, t, x, &format!("clip {} on {at}", x.id));
                    if x.link != 0 {
                        let e = members.entry(x.link).or_default();
                        e.0 += 1;
                        e.1 |= t.locked;
                        c.bad(*linked.entry(x.link).or_insert(*k) != *k, || format!("link {} spans timelines", x.link));
                    }
                }
            }
        }
        for (l, (n, locked)) in members { c.bad(n < 2 && !locked, || format!("{what}: link {l} has one member")) }
    }
    // timelines in each other: take away those that contain nothing that is left
    let mut left: BTreeMap<Id, BTreeSet<Id>> = p.sequences.iter().map(|(k, s)| (*k, s.tracks().flat_map(|t| &t.clips).filter(|c| matches!(c.kind, ClipKind::Compound | ClipKind::Multicam)).map(|c| c.sequence).collect())).collect();
    let mut depth = 0;
    while !left.is_empty() {
        let free: Vec<Id> = left.iter().filter(|x| x.1.iter().all(|i| !left.contains_key(i))).map(|x| *x.0).collect();
        if free.is_empty() { c.bad(true, || format!("timelines {:?} contain themselves", left.keys().take(4).collect::<Vec<_>>())); break }
        free.iter().for_each(|f| _ = left.remove(f));
        depth += 1;
    }
    c.bad(depth > 65, || format!("timelines lie {depth} deep"));
    c.out
}
