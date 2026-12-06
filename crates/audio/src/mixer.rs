//! Public mixer: renders any range of a sequence with meters.
use crate::dsp::{Block, CH, Q, resample};
use crate::engine::{Ctx, Fault, Stream};
use crate::meter::{MasterMeters, MeterFrame, TrackMeter};
use crate::source::Assets;
use pn_model::{Project, Sequence};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

#[derive(Clone, Debug, PartialEq)]
pub struct RenderOpts {
    /// Wait for media that is still being conformed and use long pre-rolls (export). Never set this on a realtime thread.
    pub offline: bool,
    /// Render tracks on the rayon pool (offline only).
    pub parallel: bool,
    /// Anti-click ramp inside hard clip edges in milliseconds (0 = raw cuts). Not applied where the source itself begins or ends, at through
    /// edits, or where the clip has a fade or transition.
    pub edge_ms: f32,
    /// Longest pre-roll after a seek in seconds.
    pub max_preroll: f32,
    /// Meters cost about 0.2 % of a core; off returns an empty frame.
    pub meters: bool,
    /// A bus that is given out instead of the main output, behind its fader (0: the main output). Meters stay with the main output. For listening only.
    pub listen: pn_base::Id,
    /// Tracks of sound that a layer of theirs is heard instead of (track, layer), through the strip of the track. For listening only: never offline.
    pub audition: Vec<(pn_base::Id, pn_base::Id)>,
    /// Of a field mix (`field_mix`): (order, k) every recording of a sound field gives the k-th pair of channels of AmbiX of that order, turned
    /// as its clip says; what is no sound field is silent. Never live.
    pub field: Option<(u8, u8)>,
}
impl Default for RenderOpts {
    fn default() -> Self {
        RenderOpts { offline: false, parallel: false, edge_ms: 1.0, max_preroll: 1.0, meters: true, listen: 0, audition: vec![], field: None }
    }
}
impl RenderOpts {
    pub fn offline() -> Self {
        RenderOpts { offline: true, parallel: true, max_preroll: 4.0, ..Default::default() }
    }
}

/// A timeline in which these tracks have the clips of these layers.
fn auditioned(s: &Sequence, of: &[(pn_base::Id, pn_base::Id)]) -> Sequence {
    let mut q = s.clone();
    for (track, layer) in of {
        let Some(clips) = s.audio.iter().find(|t| t.id == *layer && t.feed.layer_of == *track).map(|t| t.clips.clone()) else { continue };
        if let Some(t) = q.audio.iter_mut().find(|t| t.id == *track) {
            Arc::make_mut(t).clips = clips
        }
    }
    q
}
pub struct Mixer {
    rate: u32,
    stream: Stream,
    fault: Arc<Fault>,
    meters: MasterMeters,
    frame: MeterFrame,
    l: Vec<f32>,
    r: Vec<f32>,
    /// Impulse responses that the snapshot sounds with, kept while it does.
    responses: Vec<Arc<crate::ir::Slot>>,
    /// A timeline with layers in the place of tracks: what it was made of, and it.
    auditioned: Option<(Arc<Sequence>, Vec<(pn_base::Id, pn_base::Id)>, Arc<Sequence>)>,
}
/// Interleaved frames converted per pass.
const PASS: usize = crate::engine::MAX_PASS * Q;
impl Mixer {
    pub fn new(rate: u32) -> Mixer {
        resample::warm_up();
        Mixer {
            rate,
            stream: Stream::new(rate, 0, None),
            fault: Arc::default(),
            meters: MasterMeters::new(rate as f64),
            frame: MeterFrame::default(),
            l: vec![0.0; PASS],
            r: vec![0.0; PASS],
            responses: vec![],
            auditioned: None,
        }
    }
    pub fn rate(&self) -> u32 {
        self.rate
    }
    /// Output sample the next contiguous render starts at.
    pub fn position(&self) -> Option<i64> {
        self.stream.next()
    }
    /// Once this is true, offline renders do not wait for media any more: they end at once, with a fault.
    pub fn stop_with(&mut self, stop: Arc<AtomicBool>) {
        let _ = self.fault.stop.set(stop);
    }
    /// Why the last offline render is not what it should be: media that could not be read and is silent in the result.
    pub fn take_fault(&mut self) -> Option<String> {
        self.fault.take(self.stream.next()?)
    }
    fn ctx<'a>(&self, p: &'a Arc<Project>, assets: &'a dyn Assets, fault: &'a Fault, o: &RenderOpts) -> Ctx<'a> {
        Ctx {
            project: p,
            assets,
            fault,
            rate: self.rate,
            offline: o.offline,
            parallel: o.parallel,
            edge: o.edge_ms.max(0.0) as f64 * 1e-3,
            preroll: o.max_preroll.max(0.0) as f64,
            depth: 0,
            origin: 0,
            at: 0,
            field: o.field.filter(|_| o.offline),
            ears: !o.offline,
        }
    }
    /// How clips of a track are stretched, those that are: as a voice (1) or as anything (2), as the choices of `stretch` go. Where a clip says nothing of it that is found
    /// out of all that is heard as one with it, so that a part of it, or more of it, may be stretched otherwise.
    pub fn stretched(&self, p: &Arc<Project>, track: &pn_model::Track, clips: &[pn_base::Id], assets: &dyn Assets) -> Vec<(pn_base::Id, i32)> {
        let ctx = self.ctx(p, assets, &self.fault, &RenderOpts::offline());
        let mut out = vec![];
        for r in crate::plan::compile(p, track, self.rate, ctx.edge, 0.0) {
            let within = |c: &&Arc<pn_model::Clip>| {
                let end = pn_base::mul_div_ceil(c.end().0, self.rate as i64, pn_base::FLICKS);
                clips.contains(&c.id) && r.members.iter().any(|m| m.end == end && m.base == c.start - c.key_origin)
            };
            let here: Vec<pn_base::Id> = track.clips.iter().filter(within).map(|c| c.id).collect();
            if let Some(way) = (!here.is_empty()).then(|| crate::voice::Voice::new(&r, &ctx).way(&ctx)).flatten() {
                out.extend(here.into_iter().map(|id| (id, way)))
            }
        }
        out
    }
    /// Adopts an edited snapshot without disturbing what is playing: parameters glide, changed clips crossfade, untouched DSP state survives.
    /// `render` does this by itself when it sees a new snapshot; call it ahead of time to keep the (allocating) diff out of the render call.
    pub fn set_project(&mut self, p: &Arc<Project>, s: &Arc<Sequence>, o: &RenderOpts) {
        if !o.audition.is_empty() && !o.offline {
            let heard = match self.auditioned.take().filter(|a| Arc::ptr_eq(&a.0, s) && a.1 == o.audition) {
                Some(a) => a,
                None => (s.clone(), o.audition.clone(), Arc::new(auditioned(s, &o.audition))),
            };
            let s = heard.2.clone();
            self.auditioned = Some(heard);
            return self.adopt(p, &s, o);
        }
        self.adopt(p, s, o)
    }
    fn adopt(&mut self, p: &Arc<Project>, s: &Arc<Sequence>, o: &RenderOpts) {
        if self.stream.engine.same_snapshot(p, s) {
            return;
        }
        if self.stream.engine.sequence().is_some_and(|q| q.id != s.id) {
            self.stream.stop();
        }
        // impulse responses: a render waits for them, playing goes on until they have come
        self.meters.set_channels(s.main_format.channels(), self.rate as f64);
        self.responses = if o.offline { crate::ir::settle(p, s, self.rate) } else { crate::ir::used(p, s).iter().map(|f| crate::ir::get(f, self.rate)).collect() };
        self.stream.engine.set_snapshot(p, s, o.edge_ms.max(0.0) as f64 * 1e-3);
        self.stream.engine.listen_at(o.listen);
        self.frame.tracks.clear();
        self.frame.tracks.extend(s.audio.iter().map(|t| TrackMeter { track: t.id, ..Default::default() }));
        self.frame.buses.clear();
        self.frame.buses.extend(s.buses.iter().map(|b| TrackMeter { track: b.id, ..Default::default() }));
    }
    /// What is given out instead of the main output from here on, see `RenderOpts::listen`.
    pub fn listen_at(&mut self, bus: pn_base::Id) {
        self.stream.engine.listen_at(bus)
    }
    /// Prepares voices (opens media, allocates) for the next `frames` frames and frees what is finished. Call between renders.
    pub fn prefetch(&mut self, p: &Arc<Project>, frames: i64, assets: &dyn Assets, o: &RenderOpts) {
        let fault = self.fault.clone();
        let ctx = self.ctx(p, assets, &fault, o);
        self.stream.engine.prefetch(frames, &ctx);
    }
    /// Forgets the playback position: the next render starts with a pre-roll.
    pub fn reset(&mut self) {
        self.stream.stop()
    }
    /// Restarts integrated loudness / range / maxima.
    pub fn reset_loudness(&mut self) {
        self.meters.loud.restart_integration()
    }
    /// Renders sequence samples [start, start + out.len() / 2) as interleaved stereo. A call that does not continue the previous one seeks
    /// (pre-roll). After `set_project` + `prefetch` the call neither allocates nor locks nor blocks (with `offline` off).
    pub fn render(
        &mut self,
        p: &Arc<Project>,
        s: &Arc<Sequence>,
        start: i64,
        out: &mut [f32],
        assets: &dyn Assets,
        o: &RenderOpts,
    ) -> &MeterFrame {
        self.run(p, s, start, out, assets, o, None)
    }
    /// Like `render`; `stem` also receives every track's post-fader signal as (track index, first timeline sample, left, right) quanta. Tracks
    /// run ahead of the program bus, so start a little early to cover the head of a range (see `offline::render_stems`).
    pub fn render_stems(
        &mut self,
        p: &Arc<Project>,
        s: &Arc<Sequence>,
        start: i64,
        out: &mut [f32],
        assets: &dyn Assets,
        o: &RenderOpts,
        stem: &mut dyn FnMut(usize, i64, &[f32; Q], &[f32; Q]),
    ) -> &MeterFrame {
        let mut f = |t: usize, n: i64, b: &crate::dsp::Block| stem(t, n, &b.ch[0], &b.ch[1]);
        self.run(p, s, start, out, assets, o, Some(&mut f))
    }
    /// Renders samples [start, start + frames) of all channels of the main output, interleaved in their order (`Sequence::main_format`): as `render`, which
    /// gives the stereo of it.
    pub fn render_bed(&mut self, p: &Arc<Project>, s: &Arc<Sequence>, start: i64, out: &mut [f32], assets: &dyn Assets, o: &RenderOpts) -> &MeterFrame {
        self.begin(p, s, start, o);
        let fault = self.fault.clone();
        let ctx = self.ctx(p, assets, &fault, o);
        let channels = s.main_format.channels();
        let mut at = start;
        for c in out.chunks_mut(PASS * channels) {
            let n = c.len() / channels;
            let meters = &mut self.meters;
            let mut tap = |_: i64, b: &Block, bed: &[Block]| {
                if o.meters {
                    meters.push(b, bed)
                }
            };
            let mut put = |done: usize, f: std::ops::Range<usize>, b: &Block, bed: &[Block]| {
                let pairs = if bed.is_empty() { std::slice::from_ref(b) } else { bed };
                let to = &mut c[done * channels..(done + f.len()) * channels];
                for k in 0..channels {
                    let x = pairs.get(k / 2).map(|b| &b.ch[k % 2][f.clone()]);
                    for (i, y) in to.iter_mut().skip(k).step_by(channels).enumerate() {
                        *y = x.map_or(0.0, |x| x[i]);
                    }
                }
            };
            self.stream.render_to(at, n, &ctx, &mut tap, None, &mut put);
            at += n as i64;
        }
        self.end(at, o)
    }
    /// What was done so far, in blocks: strips of the main output, ways of tracks into a bed, sums at the main output.
    #[doc(hidden)]
    pub fn work(&self) -> [u64; 3] {
        let e = &self.stream.engine;
        [e.lanes_made, e.placed, e.graph.added]
    }
    fn begin(&mut self, p: &Arc<Project>, s: &Arc<Sequence>, start: i64, o: &RenderOpts) {
        self.set_project(p, s, o);
        if self.stream.next() != Some(start) {
            self.meters.reset();
            self.fault.begin(start);
        }
    }
    fn end(&mut self, at: i64, o: &RenderOpts) -> &MeterFrame {
        self.frame.end = at;
        if o.meters {
            let e = &mut self.stream.engine;
            self.frame.master = e.master_meter();
            self.meters.fill(&mut self.frame);
            for i in 0..self.frame.tracks.len().min(e.tracks.len()) {
                self.frame.tracks[i].bus = e.track_meter(i);
            }
            for b in &mut self.frame.buses {
                b.bus = e.graph.meter(b.track);
            }
        }
        &self.frame
    }
    fn run(
        &mut self,
        p: &Arc<Project>,
        s: &Arc<Sequence>,
        start: i64,
        out: &mut [f32],
        assets: &dyn Assets,
        o: &RenderOpts,
        mut stems: Option<&mut dyn FnMut(usize, i64, &crate::dsp::Block)>,
    ) -> &MeterFrame {
        self.begin(p, s, start, o);
        let fault = self.fault.clone();
        let ctx = self.ctx(p, assets, &fault, o);
        let mut at = start;
        for c in out.chunks_mut(PASS * CH) {
            let n = c.len() / CH;
            let (l, r, meters) = (&mut self.l[..n], &mut self.r[..n], &mut self.meters);
            let mut tap = |_: i64, b: &Block, bed: &[Block]| {
                if o.meters {
                    meters.push(b, bed)
                }
            };
            match &mut stems {
                Some(f) => self.stream.render_with(at, l, r, &ctx, &mut tap, Some(&mut **f)),
                None => self.stream.render(at, l, r, &ctx, &mut tap),
            }
            for ((f, l), r) in c.as_chunks_mut::<CH>().0.iter_mut().zip(l.iter()).zip(r.iter()) {
                f[0] = *l;
                f[1] = *r;
            }
            at += n as i64;
        }
        self.end(at, o)
    }
}
