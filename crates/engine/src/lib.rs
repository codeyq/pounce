//! Pounce engine: document + media + renderer + playback + export, shared by GUI, CLI and MCP.
pub mod adaptive;
pub mod analysis;
pub mod angles;
pub mod asleep;
pub mod background;
pub mod burnin;
pub mod drawn;
pub mod dynamic_hdr;
pub mod cache;
pub mod captions;
pub mod carry;
pub mod chosen;
pub mod export;
pub mod framing;
pub mod files;
pub mod lazy;
pub mod needs;
pub mod unheard;
pub mod numbers;
pub mod copies;
pub mod cinema;
pub mod clones;
pub mod second;
pub mod code;
pub mod damage;
pub mod disks;
pub mod farm;
pub mod frames;
pub mod hash;
pub mod health;
pub mod import;
pub mod ingest;
pub mod ingest_presets;
pub mod recording;
pub mod job;
pub mod job_log;
mod kept_ahead;
pub mod lapse;
pub mod looks;
pub mod luts;
pub mod query;
pub mod light;
pub mod light_report;
pub mod loudness;
pub mod naming;
pub mod natives;
pub mod overview;
pub mod photos;
pub mod playback;
pub mod plug;
pub mod plugins;
pub mod proxies;
#[cfg(test)]
mod play_counts;
mod rank;
pub mod reached;
pub mod relink;
pub mod render_presets;
pub mod scenes;
pub mod review;
mod shown;
pub mod sound;
pub mod sounds;
pub mod speakers;
pub mod chase;
pub mod foley;
pub mod subtitles;
pub mod capture;
pub mod takes;
pub mod thumbs;
pub mod library;
pub mod live;
pub mod live_in;
pub mod deck;
pub mod tether;
pub mod variables;
pub mod video_out;
pub mod versions;
pub mod uncovered;
pub mod watched;
pub mod spaces;
pub mod walk;

use pn_base::*;
use pn_gpu::gpu;
use pn_media::Image;
use pn_model::*;
use pn_render::*;
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

/// Engines of this process, for `shutdown_all`. A render keeps its exporter alive when the engine is gone already, so both are kept.
static LIVE: parking_lot::Mutex<Vec<(Weak<Engine>, Weak<export::Exporter>)>> = parking_lot::Mutex::new(Vec::new());
/// How long the end of the process waits for the encoder.
pub const LET_GO: Duration = Duration::from_secs(120);
/// Before the process ends, whatever the reason: renders are cancelled and have left the encoder; with `keep` unsaved work goes into an autosave
/// (a command line call that was told to save nothing leaves nothing behind).
pub fn shutdown_all(keep: bool) {
    let live = LIVE.lock().clone();
    pn_media::ofx::leave();
    // first every encoder is told, so that a slow disk below does not keep one busy
    let renders: Vec<_> = live.iter().filter_map(|l| l.1.upgrade()).collect();
    renders.iter().for_each(|x| x.close());
    for e in live.iter().filter_map(|l| l.0.upgrade()) {
        e.shutdown(keep);
    }
    for x in renders {
        x.shutdown(LET_GO);
    }
}
/// How long whoever leaves waits for a recording to end: longer than it takes to give up an encoder that does not answer.
pub const RECORDED: Duration = Duration::from_secs(30);
pub struct Engine {
    pub doc: Arc<Document>,
    pub frames: Arc<frames::FrameServer>,
    /// The timeline.
    pub playback: Arc<playback::Playback>,
    /// The media item being looked at (the source side of the viewer).
    pub source: Arc<playback::Playback>,
    pub exporter: Arc<export::Exporter>,
    pub sound: Arc<sound::Sound>,
    /// Recording of voice.
    pub voice: takes::VoiceOver,
    /// Following time code that comes in.
    pub chase: chase::Chaser,
    /// Keys that play sounds of the pool.
    pub foley: foley::Foley,
    pub capture: capture::Capture,
    /// The picture and the sound for people elsewhere.
    pub live: live::Live,
    pub video_out: video_out::VideoOut,
    /// A live input that is graded.
    pub live_in: live_in::LiveIn,
    /// A camera that is used from here.
    pub tether: tether::Tether,
    /// A deck behind a capture card.
    pub decks: deck::Decks,
    pub thumbs: Arc<thumbs::Thumbs>,
    pub files: files::Files,
    pub looks: looks::Looks,
    /// Pictures that were drawn and are kept.
    pub cache: Arc<cache::Cache>,
    /// Everything that works in the background.
    pub background: Arc<background::Background>,
    pub luts: luts::Luts,
    /// What is wrong with this Mac right now.
    pub health: Arc<health::Health>,
    /// Folders whose new files are imported.
    pub watched: watched::Watched,
}
/// A rendered picture, for whoever reads something from it.
pub struct Picture {
    pub image: Image,
    pub info: RenderInfo,
    /// Media that are not in it (the field that stands for them says nothing), or with another picture of theirs (`shown`).
    pub lacks: Vec<frames::FrameFault>,
    /// Clips that show the last picture of media that end before; with the compound they are inside of.
    pub behind: Vec<(reached::Behind, Option<(Id, String)>)>,
    /// Pictures of sequences that have another shape than theirs, in words.
    pub shapes: Vec<String>,
    project: ProjectRef,
}
impl Picture {
    /// What is not there at all.
    pub fn missing(&self) -> impl Iterator<Item = &frames::FrameFault> {
        self.lacks.iter().filter(|f| !f.shown)
    }
    /// Refuses a picture that lacks something: its numbers would be those of the field that stands for it.
    pub fn whole(&self) -> Result<()> {
        whole(&self.project, &self.lacks, self.info.complete)
    }
    /// Refuses a picture that is not to be kept as it is: one that lacks something, or an effect.
    pub fn to_keep(&self) -> Result<()> {
        self.whole()?;
        drawn(&self.info)
    }
}
/// Nothing is delivered without an effect that it has.
pub fn drawn(i: &RenderInfo) -> Result<()> {
    ensure!(i.undrawn.is_empty(), "an effect is missing from the picture: {}", i.undrawn.join("; "));
    Ok(())
}
/// Whether a picture is there, for who renders it: see `Picture::whole`.
pub(crate) fn whole(p: &Project, lacks: &[frames::FrameFault], complete: bool) -> Result<()> {
    let missing = || lacks.iter().filter(|f| !f.shown);
    let Some(f) = missing().next() else {
        ensure!(complete, "no picture: it could not be rendered completely; see the log");
        return Ok(());
    };
    let name = p.media.get(&f.media).map_or("?", |m| &m.name);
    let more = match missing().count() - 1 {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    bail!("no picture: '{name}' (clip:{}) is {}: {}{more}", f.clip, f.fault.word(), f.text)
}
/// A picture that the GPU did not draw because the system began it anew is drawn once more (a render does the same).
fn anew<T>(f: impl FnMut() -> Result<T>) -> Result<T> {
    pn_gpu::lost::retried(&|| false, f)
}
impl Drop for Engine {
    /// The thread of a player that rests looks up once a minute, and has the player and the pictures it keeps ready until then: it ends now. So do the threads of
    /// the cache, whatever they are at.
    fn drop(&mut self) {
        self.playback.shutdown();
        self.source.shutdown();
        self.cache.leave();
    }
}
impl Engine {
    pub fn new() -> Arc<Engine> {
        Engine::with(Document::default())
    }
    /// From now on files on the internal disk are held for a playhead that rests, as far as the Mac has power to spare. Without this every file
    /// counts as one on a volume that may be pulled out.
    pub fn know_volumes(&self) {
        let h = frames::Hold { volume: Box::new(files::volume_of), strained: Box::new(pn_media::strained), ..Default::default() };
        self.frames.set_hold(h)
    }
    pub fn with(doc: Document) -> Arc<Engine> {
        // plug-ins that were looked at before are effects like any other from the start
        pn_audio::au::load_known();
        pn_audio::vst3::load_known();
        pn_media::ofx::load_known();
        // and so are colour spaces of one's own
        spaces::connect();
        // a project that is saved in its archive is the archive's
        pn_model::serialize::on_saved(carry::folder::saved);
        // what a film draws with and lies beside it comes here with it
        pn_model::serialize::on_read(carry::along::taken);
        // what files of before say of documents in grey that look otherwise now
        pn_model::older::on_grey(pn_media::grey_by_profile);
        // and of DNG files that hold a tone curve, which they keep
        pn_model::older::on_curve(pn_color::dcp::holds_curve);
        let doc = Arc::new(doc);
        let frames = Arc::new(frames::FrameServer::default());
        let sound = Arc::new(sound::Sound::default());
        let player = || {
            let p = playback::Playback::new(doc.clone(), frames.clone());
            sound.attach(&p);
            p
        };
        let exporter = export::Exporter::new(doc.clone(), frames.clone());
        let background = Arc::new(background::Background::default());
        let cache = cache::Cache::new(doc.clone(), frames.clone(), background.clone());
        exporter.set_kept(&cache);
        exporter.set_mix(sound.mix_factory());
        exporter.set_assets(sound.assets.clone());
        let (playback, source) = (player(), player());
        let engine = Arc::new(Engine {
            voice: takes::VoiceOver::new(doc.clone(), sound.clone(), playback.clone()),
            chase: chase::Chaser::default(),
            foley: foley::Foley::new(doc.clone(), sound.clone(), playback.clone()),
            capture: capture::Capture::new(doc.clone(), sound.clone()),
            tether: Default::default(),
            decks: Default::default(),
            live_in: live_in::LiveIn::new(frames.clone(), [playback.clone(), source.clone()], sound.clone()),
            live: live::Live::new([playback.clone(), source.clone()], sound.clone(), exporter.clone()),
            video_out: video_out::VideoOut::new([playback.clone(), source.clone()], sound.clone()),
            playback,
            source,
            exporter,
            sound: sound.clone(),
            thumbs: Arc::new(thumbs::Thumbs::default()),
            files: files::Files::default(),
            looks: looks::Looks::default(),
            cache,
            background,
            luts: luts::Luts::default(),
            health: Arc::default(),
            watched: watched::Watched::default(),
            doc,
            frames,
        });
        engine.playback.set_cache(engine.cache.clone());
        // whoever resumes a render is there: everything wakes, not only the render (a program, once the clocks say so: `Engine::resumed`)
        let w = Arc::downgrade(&engine);
        engine.exporter.set_waker(move |how| {
            if let Some(e) = w.upgrade() {
                e.resumed(how);
            }
        });
        background::connect(&engine);
        proxies::connect(&engine);
        health::connect(&engine);
        let mut live = LIVE.lock();
        live.retain(|l| l.0.strong_count() + l.1.strong_count() > 0);
        live.push((Arc::downgrade(&engine), Arc::downgrade(&engine.exporter)));
        drop(live);
        engine.doc.set_looker(Arc::new(reached::Eyes));
        let d = Arc::downgrade(&engine.doc);
        engine.frames.on_replaced(move || {
            if let Some(d) = d.upgrade() {
                d.look_soon()
            }
        });
        // what was found to be another file is opened again with the next picture
        let (f, met) = (engine.frames.clone(), parking_lot::Mutex::new(HashMap::<Id, usize>::new()));
        engine.doc.listen(move |p, _| {
            let mut met = met.lock();
            if met.is_empty() && p.media.values().all(|m| m.replaced.is_none()) {
                return;
            }
            let now: HashMap<Id, usize> = p.media.iter().filter_map(|(id, m)| Some((*id, Arc::as_ptr(m.replaced.as_ref()?) as usize))).collect();
            let paths: std::collections::HashSet<&str> = p.media.iter().filter(|(id, _)| now.get(id) != met.get(id)).map(|(_, m)| m.path.as_str()).collect();
            pn_render::identity::look_again(paths.iter().map(std::path::Path::new));
            f.look_again(&paths);
            *met = now;
        });
        // a plug-in that came or is another one now: what is shown is drawn again
        plug::start();
        code::start();
        let shown = [&engine.playback, &engine.source].map(Arc::downgrade);
        plug::on_changed(move || shown.iter().filter_map(Weak::upgrade).map(|p| p.invalidate()).count() > 0);
        let players = [&engine.playback, &engine.source].map(Arc::downgrade);
        pn_render::steady::when_ready(move || players.iter().filter_map(Weak::upgrade).map(|p| p.invalidate()).count() > 0);
        engine
    }
    /// Ends everything this engine does; nothing new starts afterwards. Safe to call twice.
    pub fn shutdown(&self, keep: bool) {
        self.live.stop(None);
        self.video_out.stop();
        self.live_in.stop();
        self.tether.end();
        self.decks.end();
        self.exporter.close();
        self.background.shutdown();
        self.cache.shutdown();
        self.playback.shutdown();
        self.source.shutdown();
        if let Some(p) = self.sound.opened() {
            p.pause();
        }
        if keep {
            if let Err(e) = self.doc.autosave_at_end(keeper::A_WRITE) {
                loge!("engine", "autosave while closing: {e:#}");
            }
        }
        self.exporter.shutdown(LET_GO);
        self.doc.end_undo();
        self.doc.unlock();
    }
    /// A voice, a screen or a camera is recorded.
    pub fn recording(&self) -> bool {
        self.voice.busy() || self.capture.busy()
    }
    /// It ends as Stop ends it, and nobody is waited for: it is in the project, and its file whole, when `recording` says no more.
    pub fn end_recording(&self) {
        if self.voice.busy() {
            self.voice.let_go()
        }
        if self.capture.busy() {
            self.capture.let_go()
        }
    }
    pub fn project(&self) -> ProjectRef {
        self.doc.snapshot()
    }
    pub fn active(&self) -> Result<SequenceRef> {
        self.project().active().cloned().context("no active timeline — create one first")
    }
    /// Synchronous full-quality frame of a sequence (MCP views, stills, thumbnails).
    pub fn render_frame(&self, seq: &SequenceRef, t: Time, o: &RenderOpts) -> Result<Image> {
        Ok(self.render_frame_info(seq, t, o)?.0)
    }
    /// The same, with what could not be done as asked.
    pub fn render_frame_info(&self, seq: &SequenceRef, t: Time, o: &RenderOpts) -> Result<(Image, RenderInfo)> {
        let p = self.project();
        let plan = Plan::build(&p, seq, seq.rate.snap_down(t), o);
        let set = self.frames.collect(&plan);
        let lookup = self.frames.lookup(&set);
        let (img, info) = anew(|| render_image(&gpu().background, &plan, &lookup))?;
        if !info.complete {
            logw!("engine", "frame at {} rendered with missing media", t.clock())
        }
        Ok((img, info))
    }
    /// A picture, and what it lacks.
    pub fn picture(&self, plan: &Plan) -> Result<Picture> {
        self.picture_in(plan, pn_gpu::fmt::RGBA16F)
    }
    /// The same, worked out in a target of this format (`RGBA32F`: for files).
    pub fn picture_in(&self, plan: &Plan, format: pn_gpu::Fmt) -> Result<Picture> {
        self.picture_part(plan, format, [0, 0, plan.opts.w, plan.opts.h])
    }
    /// The same, of which only a part is wanted (left, top, width, height in pixels of it).
    pub fn picture_part(&self, plan: &Plan, format: pn_gpu::Fmt, part: [u32; 4]) -> Result<Picture> {
        let (image, info, lacks) = anew(|| {
            let (t, info, lacks) = self.texture(plan, format)?;
            Ok((read_part(&gpu().background, &t, space_of(plan), part)?, info, lacks))
        })?;
        Ok(Picture { image, info, lacks, behind: reached::behind_at(&plan.project, &plan.seq, plan.t), shapes: reached::shapes_at(&plan.project, &plan.seq, plan.t), project: plan.project.clone() })
    }
    /// The same for who needs some rows at a time: `take` gets the number of the first one, and their pixels.
    pub fn picture_rows(&self, plan: &Plan, format: pn_gpu::Fmt, part: [u32; 4], take: &mut dyn FnMut(usize, &[[f32; 4]])) -> Result<(RenderInfo, Vec<frames::FrameFault>)> {
        let mut next = 0;
        let q = &gpu().background;
        anew(|| {
            // (a picture is the same the second time: rows that were taken are not given again)
            let mut give = |from: usize, px: &[[f32; 4]]| {
                if from >= next {
                    take(from, px);
                    next = from + 1
                }
            };
            let ((t, info), lacks) = self.collected(plan, format, &mut |frames, once| {
                // (in 32 bits a channel it is for a file: the whole picture is never there, where that can be)
                if format == pn_gpu::fmt::RGBA32F && let Some(info) = render_rows(q, plan, frames, format, part, &mut give)? {
                    return Ok((None, info));
                }
                let (t, info) = render_texture(q, plan, frames, format, once)?;
                Ok((Some(t), info))
            })?;
            t.map_or(Ok(()), |t| read_rows(q, &t, part, &mut give))?;
            Ok((info, lacks))
        })
    }
    /// The same where it was drawn, for who looks at it there: the picture, and what it lacks.
    pub fn drawn(&self, plan: &Plan) -> Result<(pn_gpu::Tex, Vec<frames::FrameFault>)> {
        anew(|| self.texture(plan, pn_gpu::fmt::RGBA16F)).map(|(t, _, lacks)| (t, lacks))
    }
    fn texture(&self, plan: &Plan, format: pn_gpu::Fmt) -> Result<(pn_gpu::Tex, RenderInfo, Vec<frames::FrameFault>)> {
        let ((t, info), lacks) = self.collected(plan, format, &mut |frames, once| render_texture(&gpu().background, plan, frames, format, once))?;
        Ok((t, info, lacks))
    }
    /// What is drawn of the frames of a plan, which are read for it, and what it lacks. `draw` is told whether it is a photo for a file.
    fn collected<T>(&self, plan: &Plan, format: pn_gpu::Fmt, draw: &mut dyn FnMut(&dyn pn_render::Frames, bool) -> Result<T>) -> Result<(T, Vec<frames::FrameFault>)> {
        // a photo for a file is developed for this: neither it nor the engine that made it waits to be looked at again (one that an agent looks at does)
        let once = plan.seq.album && plan.opts.exact && format == pn_gpu::fmt::RGBA32F;
        let new: Vec<&Need> = plan.needs.iter().filter(|n| once && !self.frames.at_hand(n)).collect();
        let set = self.frames.collect(plan);
        if once {
            pn_media::forget_engines()
        }
        let t = draw(&self.frames.lookup(&set), once)?;
        let lacks = self.frames.lacking(plan, &set);
        drop(set);
        if once {
            new.into_iter().for_each(|n| self.frames.forget(n))
        }
        Ok((t, lacks))
    }
    /// Frame size that fits inside (w, h) with the sequence aspect.
    pub fn fit_size(seq: &Sequence, w: u32, h: u32) -> (u32, u32) {
        let k = (w as f64 / seq.width.max(1) as f64).min(h as f64 / seq.height.max(1) as f64).min(1.0);
        (((seq.width as f64 * k / 2.0).round() as u32 * 2).max(2), ((seq.height as f64 * k / 2.0).round() as u32 * 2).max(2))
    }
}
