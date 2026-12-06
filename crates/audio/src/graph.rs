//! Buses, sends and fader groups between the tracks and the program bus.
//!
//! Tracks run ahead of the program bus by the longest way through the buses (`Graph::depth`); what takes a shorter way waits in the inbox of
//! its destination. So every way has the same length and a send, its return and the direct sound meet to the sample. A graph without buses
//! has no depth and costs nothing.
use crate::bed::{self, Bed};
use crate::dsp::limiter::Limiter;
use crate::dsp::math::fader;
use crate::dsp::{Block, Q};
use crate::fx::FxChain;
use crate::engine::Lane;
use crate::live::LiveSet;
use crate::meter::{BusMeter, Levels};
use crate::strip::{Post, Strip, pan_gains};
use pn_base::{Id, Time};
use pn_model::duck::Ear;
use pn_model::schemas::{self, sp, ta};
use pn_model::{ChannelFormat, Feed, Heard, Sequence, bus_order};

const SILENCE: [f32; Q] = [0.0; Q];
/// Change of a gate per quantum (about 7 ms at 48 kHz).
const GATE: f32 = 0.2;

/// One connection of a strip: its output, or a send.
struct Edge {
    /// 0 = the strip's own output.
    send: Id,
    dest: Id,
    pre: bool,
    live: Option<LiveSet>,
    g: [f32; 2],
    gate: f32,
    open: bool,
    /// Not in the project any more; fades out.
    gone: bool,
    fresh: bool,
}
impl Edge {
    fn gains(&self) -> [f32; 2] {
        let Some(p) = &self.live else { return [1.0; 2] };
        if !p.on(sp::ON) {
            return [0.0; 2];
        }
        let v = fader(p.f(sp::LEVEL));
        pan_gains(p.f(sp::PAN)).map(|g| g * v)
    }
}
/// All connections of a track or bus.
pub(crate) struct Outs {
    rate: u32,
    edges: Vec<Edge>,
}
impl Outs {
    pub fn new(f: &Feed, id: Id, heard: &dyn Fn(Id, Id) -> bool, rate: u32) -> Outs {
        let mut o = Outs { rate, edges: vec![] };
        o.set(f, id, heard, true, Time::ZERO);
        // nothing sounds yet: no fades
        o.edges.iter_mut().for_each(|e| e.gate = e.open as u8 as f32);
        o
    }
    /// Adopts an edited feed: new connections fade in, old ones out. `sounds`: something of the strip is heard (when nothing is, the strip
    /// itself fades and its connections stay as they are).
    pub fn set(&mut self, f: &Feed, id: Id, open: &dyn Fn(Id, Id) -> bool, sounds: bool, now: Time) {
        self.edges.retain(|e| !e.gone || e.gate > 0.0);
        for e in &mut self.edges {
            let pre = |send: Id| f.sends.iter().find(|s| s.id == send).is_some_and(|s| s.params.float(schemas::send(), "pre", Time::ZERO) > 0.5);
            e.gone = e.gone || !f.edges().any(|(send, dest)| (send, dest) == (e.send, e.dest)) || e.send != 0 && pre(e.send) != e.pre;
        }
        for (send, dest) in f.edges() {
            let params = f.sends.iter().find(|s| s.id == send && send != 0).map(|s| &s.params);
            let i = self.edges.iter().position(|e| !e.gone && (e.send, e.dest) == (send, dest));
            let i = i.unwrap_or_else(|| {
                let live = params.map(|p| LiveSet::new(schemas::send(), p, self.rate as f64));
                let pre = live.as_ref().is_some_and(|l| l.on(sp::PRE));
                self.edges.push(Edge { send, dest, pre, live, g: [0.0; 2], gate: 0.0, open: false, gone: false, fresh: true });
                self.edges.len() - 1
            });
            let e = &mut self.edges[i];
            if let (Some(l), Some(p)) = (&mut e.live, params) {
                l.set(p, now);
            }
            if sounds {
                e.open = open(id, send);
            }
        }
    }
    pub fn reset(&mut self, sample: i64) {
        for e in &mut self.edges {
            if let Some(l) = &mut e.live {
                l.reset(Time::from_scale(sample, self.rate as i64));
            }
            e.fresh = true;
            e.gate = (e.open && !e.gone) as u8 as f32;
        }
    }
    pub fn pre(&self) -> bool {
        self.edges.iter().any(|e| e.pre)
    }
    /// Where its output goes, or went a moment ago.
    pub fn dest(&self) -> Option<Id> {
        let mut out = self.edges.iter().filter(|e| e.send == 0);
        out.clone().find(|e| !e.gone).or_else(|| out.next()).map(|e| e.dest)
    }
    /// Sends one quantum on its ways: (destination, what it is, pair of it, sound). `audible` is the mute ramp of the strip, which is already in `post`.
    /// `bed`: its output, where that has more than two channels, which pairs there are of it, and its format.
    pub fn run(&mut self, pre: &Block, post: &Block, bed: Option<(&Bed, u8, ChannelFormat)>, audible: (f32, f32), sample: i64, to: &mut dyn FnMut(Id, ChannelFormat, usize, &Block)) {
        const TWO: ChannelFormat = ChannelFormat::Stereo;
        for e in &mut self.edges {
            let g0 = e.gate;
            let g1 = if e.open && !e.gone { (g0 + GATE).min(1.0) } else { (g0 - GATE).max(0.0) };
            e.gate = g1;
            if let Some(l) = &mut e.live {
                if e.fresh {
                    e.fresh = false;
                    e.g = {
                        let v = fader(l.f(sp::LEVEL)) * l.on(sp::ON) as u8 as f32;
                        pan_gains(l.f(sp::PAN)).map(|g| g * v)
                    };
                }
                if l.moving() {
                    l.tick(Time::from_scale(sample + Q as i64, self.rate as i64));
                }
            } else {
                if (g0, g1) == (1.0, 1.0) {
                    match bed {
                        None => to(e.dest, TWO, 0, post),
                        Some((b, pairs, f)) => (0..bed::PAIRS).filter(|k| pairs >> k & 1 == 1).for_each(|k| to(e.dest, f, k, &b[k])),
                    }
                    continue;
                }
                if let Some((b, pairs, f)) = bed {
                    if (g0, g1) != (0.0, 0.0) {
                        for k in (0..bed::PAIRS).filter(|k| pairs >> k & 1 == 1) {
                            let mut x = b[k];
                            x.ramp(g0, g1);
                            to(e.dest, f, k, &x);
                        }
                    }
                    continue;
                }
            }
            let (from, end) = if e.live.is_some() { (e.g, e.gains()) } else { ([1.0; 2], [1.0; 2]) };
            e.g = end;
            if g0 == 0.0 && g1 == 0.0 || from == [0.0; 2] && end == [0.0; 2] {
                continue;
            }
            let (a, z) = if e.pre { (g0 * audible.0, g1 * audible.1) } else { (g0, g1) };
            let mut b = if e.pre { *pre } else { *post };
            for k in 0..2 {
                let (x, y) = (from[k] * a, end[k] * z);
                if x == y {
                    if x != 1.0 {
                        b.ch[k].iter_mut().for_each(|v| *v *= x);
                    }
                } else {
                    let d = (y - x) / Q as f32;
                    b.ch[k].iter_mut().enumerate().for_each(|(i, v)| *v *= x + d * i as f32);
                }
            }
            to(e.dest, TWO, 0, &b);
        }
    }
}

/// The fader groups of a strip, from the inside out: their gains multiply.
pub(crate) struct Group {
    rate: u32,
    live: Vec<(Id, LiveSet)>,
    g: f32,
    /// Rest of a jump caused by an edit (another group).
    off: f32,
    decay: f32,
}
impl Group {
    pub fn new(s: &Sequence, vca: Id, rate: u32) -> Group {
        Group { rate, live: Self::of(s, vca, rate), g: 1.0, off: 0.0, decay: (-(Q as f64) / (0.012 * rate as f64)).exp() as f32 }
    }
    fn of(s: &Sequence, vca: Id, rate: u32) -> Vec<(Id, LiveSet)> {
        s.groups(vca).map(|v| (v.id, LiveSet::new(schemas::vca(), &v.params, rate as f64))).collect()
    }
    fn target(&self) -> f32 {
        self.live.iter().map(|l| fader(l.1.f(0))).product()
    }
    pub fn set(&mut self, s: &Sequence, vca: Id, now: Time) {
        if s.groups(vca).map(|v| v.id).eq(self.live.iter().map(|l| l.0)) {
            self.live.iter_mut().zip(s.groups(vca)).for_each(|((_, l), v)| l.set(&v.params, now));
            return;
        }
        self.live = Self::of(s, vca, self.rate);
        self.live.iter_mut().for_each(|(_, l)| l.reset(now));
        self.off = self.g - self.target();
    }
    pub fn reset(&mut self, sample: i64) {
        let t = Time::from_scale(sample, self.rate as i64);
        self.live.iter_mut().for_each(|(_, l)| l.reset(t));
        self.off = 0.0;
        self.g = self.target();
    }
    pub fn gain(&self) -> f32 {
        self.g
    }
    /// Its gains at both ends of a quantum.
    pub fn step(&mut self, sample: i64) -> (f32, f32) {
        for (_, l) in self.live.iter_mut().filter(|l| l.1.moving()) {
            l.tick(Time::from_scale(sample + Q as i64, self.rate as i64));
        }
        self.off *= self.decay;
        if self.off.abs() < 1e-5 {
            self.off = 0.0;
        }
        let to = self.target() + self.off;
        (std::mem::replace(&mut self.g, to), to)
    }
}

/// Sum at the input of a bus. Slot `at` is the next quantum that is read; writers may be ahead of it.
struct Inbox {
    /// Slot by slot, the pairs of each.
    ring: Vec<Block>,
    pairs: usize,
    at: usize,
}
impl Inbox {
    fn new(ahead: usize, pairs: usize) -> Inbox {
        Inbox { ring: vec![Block::ZERO; (ahead + 1) * pairs], pairs, at: 0 }
    }
    fn add(&mut self, ahead: usize, pair: usize, b: &Block) {
        let n = self.ring.len() / self.pairs;
        self.ring[(self.at + ahead) % n * self.pairs + pair].add(b);
    }
    /// A pair of something of format `of`, into this which is of format `is`.
    fn deliver(&mut self, ahead: usize, of: ChannelFormat, is: ChannelFormat, pair: usize, b: &Block) {
        bed::deliver(of, is, pair, b, &mut |k, b| {
            // (while a main output or a bus changes its format, what is made for the new one goes where the old one has a place)
            if k < self.pairs {
                self.add(ahead, k, b)
            }
        })
    }
    fn take(&mut self) -> Block {
        let mut b = Block::ZERO;
        self.take_all(std::slice::from_mut(&mut b));
        b
    }
    fn take_all(&mut self, out: &mut [Block]) {
        for (k, o) in out.iter_mut().enumerate().take(self.pairs) {
            *o = std::mem::replace(&mut self.ring[self.at * self.pairs + k], Block::ZERO);
        }
        self.at = (self.at + 1) % (self.ring.len() / self.pairs);
    }
}
struct Node {
    id: Id,
    chain: FxChain,
    strip: Strip,
    lim: Limiter,
    lim_gr: f32,
    post: Post,
    /// What it is; its pairs behind the first one; how far it is folded to mono.
    format: ChannelFormat,
    more: Vec<Lane>,
    fold: f32,
    outs: Outs,
    group: Group,
    /// Buses it feeds, in the order of its connections.
    dests: Vec<Id>,
    inbox: Inbox,
    /// Frames its output and its input are ahead of the program bus.
    out: usize,
    lead: usize,
    audible: bool,
    idle: bool,
    quiet: usize,
    levels: Levels,
}
impl Node {
    fn settle(&self, rate: u32) -> usize {
        let p = &self.strip.live;
        let ms = |v: f32| (v as f64 * 1e-3 * rate as f64) as usize;
        let lim = if p.on(ta::LIM_ON) { ms(6.0 * p.f(ta::LIM_RELEASE)) } else { 0 };
        let duck = if p.on(ta::DUCK_ON) { ms(150.0 + 3.0 * p.f(ta::DUCK_RELEASE)) } else { 0 };
        (self.strip.settle() + self.chain.settle()).max(lim).max(duck)
    }
}
/// The plug-ins of a bus hear what the tracks that they listen to sound like where they are fed: earlier than what comes out of them. `lag`: quanta that the
/// strip of the bus is behind the newest one.
fn give(chain: &mut FxChain, near: &[usize], sounds: &[Block], at: usize, lag: usize) {
    if near.is_empty() {
        return;
    }
    let slots = sounds.len() / near.len();
    for k in 0..chain.len() {
        let Some((track, ahead)) = chain.ear(k) else { continue };
        let Some(i) = near.iter().position(|n| *n == track) else { continue };
        chain.give(k, &sounds[((at + 2 * slots - 1 - lag.saturating_sub(ahead / Q)) % slots) * near.len() + i]);
    }
}
pub(crate) struct Graph {
    rate: u32,
    /// Every bus before those it feeds.
    nodes: Vec<Node>,
    main: Inbox,
    format: ChannelFormat,
    /// Any bus, or the main output, has more than two channels.
    beds: bool,
    /// What a bus puts into a bed.
    bed: Box<Bed>,
    /// Blocks that were added to the main output so far.
    pub added: u64,
    depth: usize,
    /// Side-chain levels of the last quanta, `tracks` per quantum.
    keys: Vec<f32>,
    tracks: usize,
    key_at: usize,
    /// Tracks that gates and compressors of buses listen to, and their levels, frame by frame, of the last quanta.
    heard: Vec<usize>,
    taps: Vec<[f32; Q]>,
    /// Those that plug-ins of buses listen to, and their sound.
    near: Vec<usize>,
    sounds: Vec<Block>,
    tap_at: usize,
    /// Quanta that the tap of a track is ahead of its fader.
    look: usize,
    /// A bus that somebody listens to (0: nobody), and the stereo of its last quantum.
    pub heard_at: Id,
    pub tapped: Block,
}
impl Graph {
    pub fn new(s: &Sequence, heard: &Heard, rate: u32, origin: i64) -> Graph {
        let r = rate as f64;
        let order = bus_order(&s.buses).unwrap_or_default();
        let mut nodes: Vec<Node> = vec![];
        // from the main output backwards: how far ahead a bus has to be follows from where it goes
        for b in order.iter().rev().map(|i| &s.buses[*i]) {
            let dests: Vec<Id> = b.feed.edges().map(|e| e.1).collect();
            let out = dests.iter().map(|d| nodes.iter().find(|n: &&Node| n.id == *d).map_or(0, |n| n.lead)).max().unwrap_or(0);
            let (mut chain, lim) = (FxChain::new(&b.afx, r), Limiter::new(r));
            chain.origin = origin;
            chain.listen(s, b.id, &b.afx);
            let mut post = Post::new(&b.audio, r);
            post.in_bed(s.beds());
            post.route = b.feed.channels;
            post.key_of = pn_model::duck::place_of_bus(s, b);
            let mut strip = Strip::new(&b.audio, r);
            strip.listen(s, b.id, &b.audio);
            let sounds = heard.sounds(b.id);
            nodes.push(Node {
                id: b.id,
                lead: out + chain.latency() + lim.latency(),
                out,
                chain,
                strip,
                lim,
                lim_gr: 0.0,
                post,
                format: b.feed.format,
                more: (1..b.feed.format.pairs()).map(|k| Lane::new(k, &b.afx, &b.audio, r)).collect(),
                fold: (b.feed.format == ChannelFormat::Mono) as u8 as f32,
                outs: Outs::new(&b.feed, b.id, &|i, e| !sounds || heard.open(i, e), rate),
                group: Group::new(s, b.feed.vca, rate),
                dests,
                inbox: Inbox::new(0, b.feed.format.pairs()),
                audible: sounds,
                idle: true,
                quiet: 0,
                levels: Levels::new(r),
            });
        }
        nodes.reverse();
        let depth = nodes.iter().map(|n| n.lead).max().unwrap_or(0);
        for n in &mut nodes {
            n.inbox = Inbox::new((depth - n.lead) / Q, n.format.pairs());
            let b = s.bus(n.id);
            n.more.iter_mut().for_each(|l| {
                if let Some(b) = b {
                    l.chain.listen(s, b.id, &b.afx)
                }
                l.chain.origin = origin;
                l.post.key_of = n.post.key_of;
            });
        }
        let look = crate::engine::look(rate) / Q;
        let main = Inbox::new(depth / Q, s.main_format.pairs());
        let mut g = Graph { rate, nodes, main, format: s.main_format, beds: s.beds(), bed: Box::new(bed::SILENT), added: 0, depth, keys: vec![], tracks: 0, key_at: 0, heard: vec![], taps: vec![], near: vec![], sounds: vec![], tap_at: 0, look, heard_at: 0, tapped: Block::ZERO };
        g.resize(s.audio.len());
        g.listen();
        g
    }
    /// An effect of a bus needs more latency than it has.
    pub fn outgrown(&self) -> bool {
        self.nodes.iter().any(|n| n.chain.outgrown() || n.more.iter().any(|l| l.chain.outgrown()))
    }
    /// They take it: how far ahead the buses have to be is another thing then. A reset follows.
    pub fn grow(&mut self) {
        for i in (0..self.nodes.len()).rev() {
            let out = self.nodes[i].dests.iter().map(|d| self.nodes.iter().find(|n| n.id == *d).map_or(0, |n| n.lead)).max().unwrap_or(0);
            let n = &mut self.nodes[i];
            n.chain.grow();
            n.more.iter_mut().for_each(|l| l.chain.grow());
            (n.out, n.lead) = (out, out + n.chain.latency() + n.lim.latency());
        }
        self.depth = self.nodes.iter().map(|n| n.lead).max().unwrap_or(0);
        let depth = self.depth;
        for n in &mut self.nodes {
            n.inbox = Inbox::new((depth - n.lead) / Q, n.format.pairs());
        }
        self.main = Inbox::new(depth / Q, self.main.pairs);
        let tracks = std::mem::replace(&mut self.tracks, usize::MAX);
        self.resize(tracks);
        (self.heard, self.near) = (vec![usize::MAX], vec![]);
        self.listen();
    }
    /// Which tracks are to be remembered.
    fn listen(&mut self) {
        let mut heard: Vec<usize> = self.nodes.iter().flat_map(|n| n.strip.ears).filter_map(|e| if let Ear::Track(t) = e { Some(t) } else { None }).collect();
        heard.sort_unstable();
        heard.dedup();
        let mut near: Vec<usize> = self.nodes.iter().flat_map(|n| n.chain.ears().map(|e| e.1)).collect();
        near.sort_unstable();
        near.dedup();
        if heard != self.heard || near != self.near {
            self.taps = vec![[0.0; Q]; heard.len() * self.slots()];
            self.sounds = vec![Block::ZERO; near.len() * self.slots()];
            (self.heard, self.near, self.tap_at) = (heard, near, 0);
        }
    }
    fn slots(&self) -> usize {
        self.depth / Q + self.look + 1
    }
    /// A gate or compressor of a bus listens to a track, or a bus that is heard ducks under it.
    pub fn listens_to(&self, track: usize) -> bool {
        self.nodes.iter().any(|n| n.audible && (n.strip.listens_to(track) || n.chain.listens_to(track) || n.post.duck_source() == Some(track)))
    }
    pub fn keyed_by(&self, track: usize) -> bool {
        self.heard.contains(&track)
    }
    /// Levels, and the sound, of the next quantum of every track that is listened to, before its strip.
    pub fn push_taps<'a>(&mut self, of: impl Fn(usize) -> &'a [f32; Q], sound: impl Fn(usize) -> &'a Block) {
        let (n, m, slots) = (self.heard.len(), self.near.len(), self.slots());
        if n + m == 0 {
            return;
        }
        for (k, t) in self.near.iter().enumerate() {
            self.sounds[self.tap_at * m + k] = *sound(*t);
        }
        for (k, t) in self.heard.iter().enumerate() {
            self.taps[self.tap_at * n + k] = *of(*t);
        }
        self.tap_at = (self.tap_at + 1) % slots;
    }
    /// A graph that is on its way out follows the list of tracks.
    pub fn push_tracks(&mut self, s: &Sequence) {
        self.resize(s.audio.len())
    }
    fn resize(&mut self, tracks: usize) {
        if self.tracks != tracks {
            self.tracks = tracks;
            self.key_at = 0;
            self.keys = vec![0.0; tracks * (self.depth / Q + 1)];
        }
    }
    /// Pairs of channels of the main output.
    pub fn pairs(&self) -> usize {
        self.main.pairs
    }
    /// The main output, and the buses that both have, are as many channels in both.
    pub fn same_beds(&self, o: &Graph) -> bool {
        self.pairs() == o.pairs() && self.nodes.iter().all(|n| o.nodes.iter().find(|x| x.id == n.id).is_none_or(|x| x.inbox.pairs == n.inbox.pairs))
    }
    /// The format of where something goes: the main output (0) or a bus.
    pub fn format_of(&self, dest: Option<Id>) -> ChannelFormat {
        match dest.filter(|_| self.beds) {
            Some(0) => self.format,
            Some(d) => self.nodes.iter().find(|n| n.id == d).map_or(ChannelFormat::Stereo, |n| n.format),
            None => ChannelFormat::Stereo,
        }
    }
    /// Frames the tracks run ahead of the program bus.
    pub fn depth(&self) -> usize {
        self.depth
    }
    /// Frames of history behind the tracks that matter.
    pub fn settle(&self) -> usize {
        let mut total: Vec<(Id, usize)> = vec![];
        for n in self.nodes.iter().rev() {
            let after = n.dests.iter().filter_map(|d| total.iter().find(|t| t.0 == *d)).map(|t| t.1).max().unwrap_or(0);
            total.push((n.id, n.settle(self.rate) + after));
        }
        total.iter().map(|t| t.1).max().unwrap_or(0)
    }
    /// The same buses, effects and ways: an edit only changed values.
    pub fn fits(&self, s: &Sequence) -> bool {
        s.buses.len() == self.nodes.len()
            && s.main_format.pairs() == self.main.pairs
            && s.buses.iter().all(|b| {
                self.nodes.iter().any(|n| n.id == b.id && n.inbox.pairs == b.feed.format.pairs() && n.chain.same_shape(&b.afx) && b.feed.edges().map(|e| e.1).eq(n.dests.iter().copied()))
            })
    }
    /// Adopts edited values (`fits`). `c` is the sample at the program bus.
    pub fn set(&mut self, s: &Sequence, heard: &Heard, c: i64) {
        self.resize(s.audio.len());
        (self.format, self.beds) = (s.main_format, s.beds());
        let rate = self.rate;
        for n in &mut self.nodes {
            let Some(b) = s.bus(n.id) else { continue };
            let t = |x: i64| Time::from_scale(x, rate as i64);
            let at = c + n.out as i64;
            let inner = t(at + n.lim.latency() as i64);
            n.chain.set(&b.afx, inner);
            n.chain.listen(s, b.id, &b.afx);
            n.strip.live.set(&b.audio, inner);
            n.post.live.set(&b.audio, t(at));
            n.post.in_bed(s.beds());
            (n.post.route, n.format) = (b.feed.channels, b.feed.format);
            n.post.key_of = pn_model::duck::place_of_bus(s, b);
            for l in &mut n.more {
                l.chain.set(&b.afx, inner);
                l.chain.listen(s, b.id, &b.afx);
                l.strip.live.set(&b.audio, inner);
                l.post.live.set(&b.audio, t(at));
                l.post.key_of = n.post.key_of;
            }
            n.strip.listen(s, b.id, &b.audio);
            n.audible = heard.sounds(b.id);
            n.outs.set(&b.feed, b.id, &|i, e| heard.open(i, e), n.audible, t(at));
            n.group.set(s, b.feed.vca, t(at));
        }
        self.listen();
    }
    /// `c` is the sample of the next quantum at the program bus.
    pub fn reset(&mut self, c: i64) {
        self.main.ring.fill(Block::ZERO);
        self.keys.fill(0.0);
        self.taps.fill([0.0; Q]);
        self.sounds.fill(Block::ZERO);
        for n in &mut self.nodes {
            n.inbox.ring.fill(Block::ZERO);
            n.idle = true;
            n.quiet = 0;
            n.lim_gr = 0.0;
            let at = c + n.out as i64;
            n.post.reset(at, n.audible);
            n.more.iter_mut().for_each(|l| l.post.reset(at, n.audible));
            n.fold = (n.format == ChannelFormat::Mono) as u8 as f32;
            n.outs.reset(at);
            n.group.reset(at);
            n.levels.reset();
        }
    }
    /// Side-chain levels of the next quantum of every track.
    pub fn push_keys(&mut self, keys: impl Iterator<Item = f32>) {
        let i = self.key_at * self.tracks;
        for (k, v) in self.keys[i..i + self.tracks].iter_mut().zip(keys) {
            *k = v;
        }
        self.key_at = (self.key_at + 1) % (self.depth / Q + 1);
    }
    /// A quantum of a track for `dest`.
    pub fn add(&mut self, dest: Id, of: ChannelFormat, pair: usize, b: &Block) {
        let lead = self.depth;
        if dest == 0 {
            self.main.deliver(lead / Q, of, self.format, pair, b);
            self.added += 1;
        } else if let Some(n) = self.nodes.iter_mut().find(|n| n.id == dest) {
            n.inbox.deliver((lead - n.lead) / Q, of, n.format, pair, b);
        }
    }
    /// The next quantum of the program bus, all pairs of it; `c` is its first sample. The tracks have added theirs.
    pub fn run(&mut self, c: i64, out: &mut [Block]) {
        for i in 0..self.nodes.len() {
            if self.nodes[i].inbox.pairs > 1 {
                self.run_bed(i, c);
                continue;
            }
            // later nodes are the destinations
            let (head, tail) = self.nodes.split_at_mut(i + 1);
            let n = &mut head[i];
            let at = c + n.out as i64;
            let s = at + n.lim.latency() as i64;
            let mut b = n.inbox.take();
            bed::fold(&mut b, &mut n.fold, n.format == ChannelFormat::Mono);
            let silent = b.is_zero();
            if n.idle && silent {
                n.lim_gr = 0.0;
                n.strip.gate_gr = 0.0;
                n.strip.comp_gr = 0.0;
            } else {
                if n.idle {
                    n.idle = false;
                    n.quiet = 0;
                    n.chain.reset(s, Time::ZERO);
                    n.strip.reset(s);
                    n.lim.reset();
                }
                b.sanitize();
                let lag = (self.depth - n.out) / Q + self.look;
                give(&mut n.chain, &self.near, &self.sounds, self.tap_at, lag);
                n.chain.process(&mut b, s, Time::ZERO);
                // (a tap is ahead of the fader of its track by its look-ahead and its limiter, the strip of a bus of its output by its limiter)
                let (m, slots) = (self.heard.len(), self.depth / Q + self.look + 1);
                let lag = (self.depth - n.out) / Q + self.look;
                let key = n.strip.keyed().map(|k| {
                    k.map(|k| match k {
                        Ear::Track(t) => self.heard.iter().position(|h| *h == t).map_or(&SILENCE, |i| &self.taps[((self.tap_at + 2 * slots - 1 - lag) % slots) * m + i]),
                        _ => &SILENCE,
                    })
                });
                n.strip.process_keyed(&mut b, s, key);
                let p = &n.strip.live;
                n.lim_gr = n.lim.process(&mut b, p.f(ta::LIM_CEILING), p.f(ta::LIM_RELEASE), p.on(ta::LIM_ON));
                if !silent || b.peak_max() > 1e-7 {
                    n.quiet = 0;
                } else {
                    n.quiet += 1;
                    n.idle = n.quiet > 4 + (n.lead - n.out + n.chain.settle()) / Q;
                }
            }
            // tracks are ahead of this bus by depth - out
            let slots = self.depth / Q + 1;
            let lag = (self.depth - n.out) / Q;
            let key = n.post.duck_source().filter(|t| *t < self.tracks).map_or(0.0, |t| self.keys[((self.key_at + 2 * slots - 1 - lag) % slots) * self.tracks + t]);
            let goes = match n.outs.dest().filter(|_| self.beds) {
                Some(0) => self.format,
                Some(d) => tail.iter().find(|t| t.id == d).map_or(ChannelFormat::Stereo, |t| t.format),
                None => ChannelFormat::Stereo,
            };
            let placed = goes.pairs() > 1;
            let pre = if placed || n.outs.pre() { b } else { Block::ZERO };
            let a0 = n.post.audible;
            n.post.process(&mut b, at, key, n.audible);
            let pairs = if placed { n.post.place(&pre, goes, &mut self.bed) } else { 0 };
            let (x, y) = n.group.step(at);
            b.ramp(x, y);
            (0..bed::PAIRS).filter(|k| pairs >> k & 1 == 1).for_each(|k| self.bed[k].ramp(x, y));
            n.levels.push(&b);
            if n.id == self.heard_at {
                self.tapped = b;
            }
            let (audible, lead, main, added, is) = ((a0, n.post.audible), n.out, &mut self.main, &mut self.added, self.format);
            n.outs.run(&pre, &b, placed.then_some((&*self.bed, pairs, goes)), audible, at, &mut |dest, of, pair, b| {
                if dest == 0 {
                    main.deliver(lead / Q, of, is, pair, b);
                    *added += 1;
                } else if let Some(d) = tail.iter_mut().find(|d| d.id == dest) {
                    d.inbox.deliver((lead - d.lead) / Q, of, d.format, pair, b);
                }
            });
        }
        self.main.take_all(out)
    }
    /// The same for a bus of more than two channels: all its pairs as one, as in the main output. Its output goes on channel by channel; what its sends take
    /// is the stereo of it.
    fn run_bed(&mut self, i: usize, c: i64) {
        let (head, tail) = self.nodes.split_at_mut(i + 1);
        let n = &mut head[i];
        let pairs = n.inbox.pairs;
        let at = c + n.out as i64;
        let s = at + n.lim.latency() as i64;
        let w = &mut self.bed[..pairs];
        n.inbox.take_all(w);
        let silent = w.iter().all(Block::is_zero);
        if n.idle && silent {
            (n.lim_gr, n.strip.gate_gr, n.strip.comp_gr) = (0.0, 0.0, 0.0);
        } else {
            if n.idle {
                (n.idle, n.quiet) = (false, 0);
                n.chain.reset(s, Time::ZERO);
                n.strip.reset(s);
                n.lim.reset();
                for l in &mut n.more {
                    l.chain.reset(s, Time::ZERO);
                    l.strip.reset(s);
                    l.lim.reset();
                }
            }
            w.iter_mut().for_each(Block::sanitize);
            let lag = (self.depth - n.out) / Q + self.look;
            give(&mut n.chain, &self.near, &self.sounds, self.tap_at, lag);
            n.more.iter_mut().for_each(|l| give(&mut l.chain, &self.near, &self.sounds, self.tap_at, lag));
            let (one, rest) = w.split_at_mut(1);
            n.chain.process(&mut one[0], s, Time::ZERO);
            n.strip.begin(&mut one[0], s);
            for (l, b) in n.more.iter_mut().zip(rest) {
                l.chain.process(b, s, Time::ZERO);
                l.strip.begin(b, s);
            }
            let (m, slots) = (self.heard.len(), self.depth / Q + self.look + 1);
            let lag = (self.depth - n.out) / Q + self.look;
            let key = n.strip.keyed().map(|k| {
                k.map(|k| match k {
                    Ear::Track(t) => self.heard.iter().position(|h| *h == t).map_or(&SILENCE, |i| &self.taps[((self.tap_at + 2 * slots - 1 - lag) % slots) * m + i]),
                    _ => &SILENCE,
                })
            });
            if n.strip.gates() {
                let own = bed::levels(w);
                let key = key[0].unwrap_or(&own);
                n.strip.gate(&mut w[0], key);
                n.more.iter_mut().zip(&mut w[1..]).for_each(|(l, b)| l.strip.gate(b, key));
            }
            n.strip.equalise(&mut w[0]);
            n.more.iter_mut().zip(&mut w[1..]).for_each(|(l, b)| l.strip.equalise(b));
            if n.strip.compresses() {
                let own = bed::levels(w);
                let key = key[1].unwrap_or(&own);
                n.strip.compress(&mut w[0], key);
                n.more.iter_mut().zip(&mut w[1..]).for_each(|(l, b)| l.strip.compress(b, key));
            } else {
                n.strip.comp_gr = 0.0;
            }
            let p = &n.strip.live;
            let (ceiling, release, on) = (p.f(ta::LIM_CEILING), p.f(ta::LIM_RELEASE), p.on(ta::LIM_ON));
            let (mut need, mut busy) = n.lim.detect(&w[0], ceiling, on);
            for (l, b) in n.more.iter_mut().zip(&w[1..]) {
                let (x, y) = l.lim.detect(b, ceiling, on);
                need.iter_mut().zip(&x).for_each(|(n, x)| *n = n.min(*x));
                busy |= y;
            }
            n.lim_gr = n.lim.apply(&mut w[0], &need, busy, release);
            n.more.iter_mut().zip(&mut w[1..]).for_each(|(l, b)| _ = l.lim.apply(b, &need, busy, release));
            if !silent || w.iter().any(|b| b.peak_max() > 1e-7) {
                n.quiet = 0;
            } else {
                n.quiet += 1;
                n.idle = n.quiet > 4 + (n.lead - n.out + n.chain.settle()) / Q;
            }
        }
        let slots = self.depth / Q + 1;
        let lag = (self.depth - n.out) / Q;
        let key = n.post.duck_source().filter(|t| *t < self.tracks).map_or(0.0, |t| self.keys[((self.key_at + 2 * slots - 1 - lag) % slots) * self.tracks + t]);
        let pre = if n.outs.pre() { bed::lo_ro(w) } else { Block::ZERO };
        let a0 = n.post.audible;
        n.post.process(&mut w[0], at, key, n.audible);
        n.more.iter_mut().zip(&mut w[1..]).for_each(|(l, b)| l.post.process(b, at, key, n.audible));
        let (x, y) = n.group.step(at);
        w.iter_mut().for_each(|b| b.ramp(x, y));
        let stereo = bed::lo_ro(w);
        n.levels.push(&stereo);
        if n.id == self.heard_at {
            self.tapped = stereo;
        }
        let (audible, lead, main, added, is) = ((a0, n.post.audible), n.out, &mut self.main, &mut self.added, self.format);
        let all = (1u8 << pairs) - 1;
        n.outs.run(&pre, &stereo, Some((&*self.bed, all, n.format)), audible, at, &mut |dest, of, pair, b| {
            if dest == 0 {
                main.deliver(lead / Q, of, is, pair, b);
                *added += 1;
            } else if let Some(d) = tail.iter_mut().find(|d| d.id == dest) {
                d.inbox.deliver((lead - d.lead) / Q, of, d.format, pair, b);
            }
        });
    }
    /// Frames that the output of a bus is ahead of the program bus.
    pub fn ahead_of(&self, bus: Id) -> Option<usize> {
        self.nodes.iter().find(|n| n.id == bus).map(|n| n.out)
    }
    /// The first effect of a bus that does not do what it should, and why.
    pub fn fault(&self) -> Option<(&'static str, &str)> {
        self.nodes.iter().find_map(|n| n.chain.fault().or_else(|| n.more.iter().find_map(|l| l.chain.fault())))
    }
    pub fn meter(&mut self, bus: Id) -> BusMeter {
        let Some(n) = self.nodes.iter_mut().find(|n| n.id == bus) else { return BusMeter::default() };
        let (peak, rms) = n.levels.take();
        BusMeter { peak, rms, gate: n.strip.gate_gr, comp: n.strip.comp_gr, limit: n.lim_gr, duck: n.post.duck_gr }
    }
    pub fn rest_levels(&mut self) {
        self.nodes.iter_mut().for_each(|n| n.levels.reset())
    }
}
