//! A timeline as if it were a recording: its pictures are drawn one after the other for whoever looks at recordings. So people are found in compound clips, in the angles of multicam clips and in
//! compositions as they are in footage, and what is found there is followed in the same way.
use super::*;
use pn_engine::Engine;
use pn_media::{FrameColor, FrameRef, Layout, PixelBuffer, Priority, VideoFrame};
use pn_render::{Plan, RenderOpts};

/// Long side of what is drawn: as footage is read (`privacy::LARGE`).
const LARGE: u32 = 3840;

struct Played {
    engine: Arc<Engine>,
    p: ProjectRef,
    seq: SequenceRef,
    info: VideoStream,
    o: RenderOpts,
    /// Only there because a frame has to have one.
    pb: PixelBuffer,
}
/// What is seen inside of a compound clip, of the angle that a multicam clip shows, or of a composition.
pub(super) fn of(app: &App, p: &ProjectRef, seq: &SequenceRef, c: &ClipRef) -> Result<Footage> {
    let id = c.id;
    let inner = if c.kind == ClipKind::Comp {
        let alone = pn_render::lies::Alone::of(p, seq, id).with_context(|| format!("clip:{id} is not on a video track"))?;
        let before = c.start - seq.rate.from_frame(*alone.frames.start());
        let bare = Clip { id, kind: c.kind, comp: c.comp, gen_params: c.gen_params.clone(), key_origin: c.key_origin - before, dur: seq.rate.from_frame(alone.frames.clone().count() as i64), ..Default::default() };
        Sequence { width: seq.width, height: seq.height, rate: seq.rate, video: vec![Arc::new(Track { id: 1, clips: vec![Arc::new(bare)], ..Default::default() })], ..Default::default() }
    } else {
        let mut s = Sequence::clone(p.seq(c.sequence).with_context(|| format!("the timeline inside of clip:{id} is missing"))?);
        if c.kind == ClipKind::Multicam {
            ensure!((c.angle as usize) < s.video.len(), "clip:{id} shows an angle that its timeline does not have");
            s.video.iter_mut().enumerate().for_each(|(k, t)| {
                let t = Arc::make_mut(t);
                (t.muted, t.solo) = (k != c.angle as usize, false)
            })
        }
        s
    };
    let frames = inner.frame_count();
    ensure!(frames > 0, "clip:{id} has nothing inside");
    let (w, h) = Engine::fit_size(&inner, LARGE, LARGE);
    let o = RenderOpts { output: Some("rec709".into()), ..RenderOpts::new(w, h) };
    let info = VideoStream { codec: "timeline".into(), width: inner.width.max(1), height: inner.height.max(1), coded_w: w, coded_h: h, par: 1.0, rate: inner.rate, frames, duration: inner.rate.from_frame(frames), bit_depth: 10, ..Default::default() };
    let name = if c.name.is_empty() { inner.name.clone() } else { c.name.clone() };
    let media = MediaItem { name, info: pn_model::MediaInfo { video: vec![info.clone()], duration: info.duration, ..Default::default() }, ..Default::default() };
    let src = Arc::new(Played { engine: app.engine.clone(), p: p.clone(), seq: Arc::new(inner), info, o, pb: PixelBuffer::new(16, 16, pn_gpu::fourcc(b"BGRA"))?.freeze() });
    Ok(Footage { media: Arc::new(media), stream: 0, src })
}
impl VideoSource for Played {
    fn info(&self) -> &VideoStream {
        &self.info
    }
    fn frame_count(&self) -> i64 {
        self.info.frames
    }
    fn frame_at(&self, t: Time) -> i64 {
        self.info.rate.to_frame(t).clamp(0, self.info.frames - 1)
    }
    fn frame_pts(&self, i: i64) -> Time {
        self.info.rate.from_frame(i)
    }
    fn try_get(&self, _: i64) -> Option<FrameRef> {
        None
    }
    fn get(&self, i: i64) -> Result<FrameRef> {
        let i = i.clamp(0, self.info.frames - 1);
        let plan = Plan::build(&self.p, &self.seq, self.frame_pts(i), &self.o);
        let (tex, lacks) = self.engine.drawn(&plan)?;
        // (a picture without one of its recordings says nothing about who is in that)
        if let Some(x) = lacks.iter().find(|f| !f.shown) {
            bail!("a picture of '{}' inside of it is not there: {}", self.p.media.get(&x.media).map_or("a recording", |m| m.name.as_str()), x.text)
        }
        let (w, h) = (tex.width() as f32, tex.height() as f32);
        Ok(Arc::new(VideoFrame { pb: self.pb.clone(), index: i, pts: self.frame_pts(i), dur: self.info.rate.frame_dur(), crop: [0.0, 0.0, w, h], layout: Layout::Rgba, color: FrameColor::default(), planes: vec![tex], concealed: false }))
    }
    fn request(&self, i: i64, _: Priority, done: Box<dyn FnOnce(Result<FrameRef>) + Send>) {
        done(self.get(i))
    }
    fn hint(&self, _: u64, _: i64, _: i32, _: u32, _: u32) {}
    fn is_hardware(&self) -> bool {
        false
    }
}
/// What lies inside of a clip, by what it is now: the timelines and compositions in it, as deep as they go, and which files their recordings are. Of a clip of footage nothing.
pub(super) fn inside(p: &pn_model::Project, c: &Clip) -> Vec<u64> {
    let (mut out, mut done, mut todo) = (vec![], std::collections::BTreeSet::new(), vec![]);
    let mut add = |c: &Clip, todo: &mut Vec<(bool, Id)>| match c.kind {
        ClipKind::Compound | ClipKind::Multicam => todo.push((true, c.sequence)),
        ClipKind::Comp => todo.push((false, c.comp)),
        _ => {}
    };
    let hash = |v: serde_json::Result<Vec<u8>>| pn_base::hash64(&v.unwrap_or_default(), 0);
    add(c, &mut todo);
    if c.is_nested() {
        out.push(c.angle as u64)
    }
    while let Some(x) = todo.pop() {
        if !done.insert(x) {
            continue;
        }
        if let Some(s) = p.seq(x.1).filter(|_| x.0) {
            out.push(hash(serde_json::to_vec(&**s)));
            for k in s.video.iter().flat_map(|t| &t.clips) {
                out.extend(p.media.get(&k.media).map(|m| m.info.stamp()));
                add(k, &mut todo)
            }
        } else if let Some(g) = p.comp(x.1).filter(|_| !x.0) {
            out.push(hash(serde_json::to_vec(&**g)));
            out.extend(g.all_nodes().iter().filter_map(|n| p.media.get(&n.media)).map(|m| m.info.stamp()))
        }
    }
    out
}
