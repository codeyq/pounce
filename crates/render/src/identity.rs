//! The identity of a picture: a key of everything that can change a pixel of it. Two plans with one key give the same picture, bit for bit, so a
//! picture that was kept under its key can take the place of making it again.
//!
//! What is forgotten here is a wrong picture on the screen, so forgetting is made hard. The structures of a plan and of the model are taken apart
//! field by field, without `..`: a new field does not compile until somebody has decided here. Structures below them are written with all their
//! fields by name (`canon`). What is left out on purpose is marked `_` and is either evaluated by the plan already or cannot be seen;
//! `tests/identity.rs` changes every parameter and every field and compares pictures with keys, and looks for reads of what is left out.
//!
//! Parameters count by what they can be around the moment (`AROUND`): a keyframe that is changed minutes away leaves the picture alone.
mod canon;
mod files;
mod memo;
use crate::plan::Woven;
use crate::*;
use canon::Canon;
use files::Files;
use memo::Memo;

#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Key(pub [u64; 2]);
impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:016x}{:016x}", self.0[0], self.0[1])
    }
}
impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}
impl Key {
    pub fn parse(s: &str) -> Option<Key> {
        let half = |r: std::ops::Range<usize>| u64::from_str_radix(s.get(r)?, 16).ok();
        (s.len() == 32).then_some(Key([half(0..16)?, half(16..32)?]))
    }
    fn of(b: &[u8]) -> Key {
        Key([hash64(b, 0x9e37), hash64(b, 0x7f4a)])
    }
}
/// What the picture of a plan is.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Identity {
    pub key: Key,
    /// No file it is made from has changed lately: whoever made the picture cannot have read an older one. Pictures are kept only then.
    pub rested: bool,
}
/// A file whose picture is another one all the time, such as a live input: it is named by the picture that it has (`picture`), and nothing drawn of it is
/// kept. None: it is a file again.
pub fn live(path: &std::path::Path, picture: Option<u64>) {
    files::live(path, picture)
}
/// Files that were found to be others than before: their pictures have other names from the next one on.
pub fn look_again<'a>(paths: impl Iterator<Item = &'a std::path::Path>) {
    Files::global().again(paths)
}
/// What a file is, as pictures are named by it (0: it is not there): whoever draws with a file and looks here draws what the name of the picture says, also in the
/// moment in which the file is exchanged. `fresh`: as it is right now.
pub(crate) fn held_by(p: &std::path::Path, fresh: bool) -> u64 {
    Files::global().see(p, fresh).id
}
/// The same, right now.
pub(crate) fn file_now(p: &std::path::Path) -> u64 {
    held_by(p, true)
}
/// Why a picture has no identity.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Unkeyed {
    /// A clip alone or a key instead of the picture: something to look at for a moment.
    Passing,
    /// Media is missing.
    Offline,
    /// A picture of an image sequence whose file cannot be named: the pictures may change one by one without the sequence seeming to. (Those that can
    /// are each named by their own file.)
    ImageSequence,
}
/// A parameter may be read this far from the moment that is shown (motion blur looks half a frame around it).
const AROUND: Time = Time::SECOND;

thread_local! { static LISTED: std::cell::RefCell<Option<Vec<std::path::PathBuf>>> = const { std::cell::RefCell::new(None) } }
/// Identity of a part of the project that does not depend on the moment.
#[derive(Default)]
struct Part {
    key: Key,
    /// Some parameter has keyframes.
    moving: bool,
    /// Files it names.
    files: Vec<std::path::PathBuf>,
    /// Colour spaces it names: those of one's own are what they are made of, whenever it is asked.
    spaces: Vec<String>,
    /// Plug-ins it names: what they are made of, whenever it is asked.
    plugs: Vec<String>,
    outlines: Vec<Outline>,
}
#[derive(Default)]
struct Parts {
    clips: Memo<Clip, Part>,
    grades: Memo<Grade, Part>,
    media: Memo<MediaItem, Part>,
    tracks: Memo<Track, Part>,
    /// Of titles: every parameter with all its keyframes, read at any time.
    titles: Memo<Clip, Part>,
}
fn parts() -> &'static Parts {
    static P: OnceLock<Parts> = OnceLock::new();
    P.get_or_init(Parts::default)
}
impl Plan {
    /// What the picture of this plan is. The way it is made (`exact`, `live`) is not part of it: pictures that were not made completely and with
    /// the final shaders must not be kept (`RenderInfo::final_`).
    pub fn identity(&self) -> Result<Identity, Unkeyed> {
        self.walk(true, false)
    }
    /// The same with a look at every file right now: for whoever has just made the picture and wants to keep it. What was decoded a moment ago was
    /// decoded from the file that is there only if nobody has touched it since.
    pub fn identity_now(&self) -> Result<Identity, Unkeyed> {
        self.walk(true, true)
    }
    /// Every file that the identity of this picture names (LUTs, pictures of titles, configurations of colour, what compositions read, the templates of
    /// graphics, ...): what has to be there wherever the picture is made again, beside the recordings of its media.
    pub fn files(&self) -> Vec<std::path::PathBuf> {
        LISTED.set(Some(vec![]));
        let _ = self.told(true, false);
        LISTED.take().unwrap_or_default()
    }
    /// What has to be done for this picture, whichever source frames it is made of: pictures with the same recipe cost about the same.
    pub fn recipe(&self) -> Result<Key, Unkeyed> {
        self.walk(false, false).map(|i| i.key)
    }
    /// What the project makes of this picture, also where it has no identity because of the files behind it: whether two projects draw the same.
    pub fn said(&self) -> Key {
        self.told(true, false).0.key
    }
    fn walk(&self, moment: bool, fresh: bool) -> Result<Identity, Unkeyed> {
        match self.told(moment, fresh) {
            (_, Some(no)) => Err(no),
            (id, None) => Ok(id),
        }
    }
    fn told(&self, moment: bool, fresh: bool) -> (Identity, Option<Unkeyed>) {
        thread_local! { static BYTES: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) } }
        BYTES.with_borrow_mut(|out| {
            out.clear();
            let mut w = Walk::new(out, self, moment, fresh);
            w.plan(self);
            (Identity { rested: w.rested, key: Key::of(w.out) }, w.no)
        })
    }
}
/// What frames of a recording are and how they are read, and by what: whatever is kept of some between two pictures is found by this. `l`: what they are drawn by
/// (`Layer::read`), which has nothing else of the clip, so that what is not in here is not in the picture either.
pub(crate) fn of_frames(p: &Plan, l: &Layer, needs: &[usize]) -> Key {
    let mut out = vec![];
    let mut w = Walk::new(&mut out, p, true, false);
    [p.opts.quality as u64, p.opts.decode as u64].into_iter().for_each(|v| w.num(v));
    for n in needs {
        w.num(*n as u64);
        w.need(p, &p.needs[*n])
    }
    // (made for this: nobody asks for its part again)
    w.layer_of(p, l, &clip_part(&l.clip), AROUND);
    Key::of(w.out)
}
impl RenderInfo {
    /// The picture is what its plan means: nothing was missing, stood in for something else, or was made by code that is being replaced.
    pub fn final_(&self) -> bool {
        self.complete && self.interpreted == 0 && self.warnings.is_empty() && self.lacks.is_empty()
    }
}
struct Walk<'a> {
    out: &'a mut Vec<u8>,
    rested: bool,
    no: Option<Unkeyed>,
    moment: bool,
    fresh: bool,
    /// The configuration of the project, which may have the files that effects name.
    ocio: &'a str,
}
fn num(out: &mut Vec<u8>, v: u64) {
    Canon(out).num(v)
}
fn text(out: &mut Vec<u8>, s: &str) {
    Canon(out).text(s)
}
fn key(out: &mut Vec<u8>, k: Key) {
    k.0.iter().for_each(|v| num(out, *v))
}
impl<'a> Walk<'a> {
    /// Begun with what every picture depends on.
    fn new(out: &'a mut Vec<u8>, p: &'a Plan, moment: bool, fresh: bool) -> Walk<'a> {
        let color = &p.project.color;
        let mut w = Walk { out, rested: true, no: None, moment, fresh, ocio: &color.ocio };
        w.key(Key(files::machine()));
        canon::write(w.out, color);
        if !color.ocio.is_empty() {
            w.named(&color.ocio);
            crate::ocio::files(&color.ocio).iter().for_each(|f| w.file(f))
        }
        w
    }
    fn num(&mut self, v: u64) {
        num(self.out, v)
    }
    fn f32(&mut self, v: f32) {
        self.num(v.to_bits() as u64)
    }
    fn key(&mut self, k: Key) {
        key(self.out, k)
    }
    fn time(&mut self, t: Time) {
        if self.moment {
            self.num(t.0 as u64)
        }
    }
    fn seen(&mut self, s: files::Seen) {
        self.rested &= s.rested;
        self.num(s.id)
    }
    fn file(&mut self, p: &std::path::Path) {
        LISTED.with_borrow_mut(|l| l.as_mut().map(|l| l.push(p.to_path_buf())));
        let s = Files::global().see(p, self.fresh);
        // (a render calls what it holds by what it was)
        let held = crate::held::now().and_then(|h| h.named(p)).map(|n| n.0);
        self.seen(files::Seen { id: held.unwrap_or(s.id), ..s })
    }
    fn named(&mut self, s: &str) {
        text(self.out, s);
        if let Some(p) = path_of(s) {
            self.file(&p)
        }
    }
    fn space(&mut self, s: ColorSpace) {
        let ColorSpace { gamut, tf } = s;
        // one of one's own is what it is made of
        match gamut {
            pn_color::Gamut::Own(_) => self.num(gamut.number()),
            _ => canon::write(self.out, &gamut),
        }
        self.num(tf.number())
    }
    fn plan(&mut self, p: &Plan) {
        // project: what layers and needs say of it, and its colour settings
        // what stands over a multicam timeline is in its layers: their grade and the time of it
        let Plan { project, seq, t, opts, out, working, drt, peak, ends /* of the settings and the output, but for what is marked in it */, items, texts: _ /* which items there are */, needs, wishes, over: _, pair, window } = p;
        let Sequence {
            id: _,
            name: _,
            rate,
            width,
            height,
            sample_rate: _,
            start_tc,
            drop_frame,
            bin: _,
            multicam: _,
            gapless: _, // where clips lie is seen by themselves
            auto: _,
            angle_sound: _,
            sound_angle: _,
            off: _,
            decompose: _,
            album, // photographs have an HDR of their own
            sphere, // effects go on over its borders; what its clips do with it is in their layers
            stereo: _, // the eye that is drawn is in the plan
            vr180,
            video: _,
            audio: _,
            subs: _, // with titles
            markers: _,
            comments: _,
            mark_in: _,
            mark_out: _,
            sound_in: _,
            sound_out: _,
            grade,
            fx: _, // with the layers they are on
            sizing,
            master: _,
            master_fx: _,
            master_muted: _,
            main_format: _,
            automation_follows: _,
            position_lock: _,
            markers_stay: _,
            guides: _,
            buses: _,
            vcas: _,
            linked: _,
            folders: _,
            script: _,
            notes: _,
            scaling,
            pixels: _,    // of what is stored: a frame is as it is seen
            output: _,    // out
            peak_nits: _, // peak
            target: _,    // the plan is made for it: its project and its timeline have it in them
            trims: _,
            loudness: _,
            true_peak: _,
            // (who did it changes no picture)
            by_ai: _,
            // (nor does where it came from, or what is handed on with its master)
            came: _,
            dolby: _,
            others: _,
            went: _,
        } = &**seq;
        [rate.num as u64, rate.den as u64, *width as u64, *height as u64, start_tc.0 as u64, *drop_frame as u64 | (*sphere as u64) << 1 | (*vr180 as u64) << 3 | ((*album && out.tf == pn_color::Transfer::Pq) as u64) << 2]
            .into_iter()
            .for_each(|v| self.num(v));
        let RenderOpts {
            w,
            h,
            quality,
            exact: _,
            live: _,
            marks: _, // ends
            bypass_grades,
            raw,
            proxy: _, // which files are needed
            optimised: _,
            decode, // needs, and how the mosaic of a sensor is read
            transparent,
            only,
            bypass_fx,
            bypass_comps,
            key,
            roi,
            cut,
            hide_subtitles: _, // which items there are
            subtitles_of: _,   // the same
            hide_watermark: _, // the same
            output: _,         // out
            peak_nits: _,      // peak
            unfinished,
            beyond,
            parts: _, // Content, and what is kept of a node
            look: _,  // of a plan that is built there is none: it is another timeline
            eye,
            target: _,         // Layer::grade, and the settings of the project
        } = opts;
        if only.is_some() || key.is_some() || roi.is_some() || cut.is_some() {
            self.no = Some(Unkeyed::Passing)
        }
        let flags = *bypass_grades as u64 | (*raw as u64) << 1 | (*transparent as u64) << 2 | (*bypass_fx as u64) << 3 | (*bypass_comps as u64) << 4 | (*scaling as u64) << 5 | (*unfinished as u64) << 32 | ((*beyond && out.tf.signal()) as u64) << 33 | (*eye as u64) << 40 | (if *quality == Quality::Draft { *decode as u64 } else { 1 }) << 8;
        [*w as u64, *h as u64, *quality as u64, flags, *drt as u64, peak.to_bits() as u64].into_iter().for_each(|v| self.num(v));
        // (one with stripes is none that a render takes)
        if ends.as_ref().and_then(|e| e.legal).is_some_and(|l| l.mark) {
            self.num(hash64(b"marked", 0))
        }
        // networks that somebody gave: what is made with them, and what stands there where they are not
        networks::versions(project).into_iter().for_each(|n| self.num(n));
        self.space(*out);
        self.space(*working);
        let around = AROUND.max(seq.rate.frame_dur());
        match grade {
            None => self.num(0),
            Some(g) => {
                self.num(1);
                // what depends on the time in it counts from the start of the timeline
                self.time(*t);
                self.grade(g, *t, around);
            }
        }
        // (a picture that is not sized is called what it was)
        if !sizing.is_empty() {
            let mut part = Part::default();
            still(self.out, sizing, &mut part);
            if self.moment {
                moving(self.out, sizing, *t, around)
            }
            self.part(&part);
            if part.moving {
                self.time(*t)
            }
        }
        self.num(needs.len() as u64);
        needs.iter().for_each(|n| self.need(p, n));
        // (vector graphics that are drawn larger than they are by themselves; a picture without any is called what it was)
        if !wishes.is_empty() {
            self.num(wishes.len() as u64);
            for n in wishes {
                self.named(&n.path);
                text(self.out, &format!("{:?}", n.view));
            }
        }
        // both eyes in one picture are what each is; an eye has its floating window
        if let Some(two) = pair {
            self.num(hash64(b"pair", 0));
            two.iter().for_each(|e| self.plan(e))
        }
        if let Some(w) = window {
            self.f32(w[0]);
            self.f32(w[1])
        }
        self.num(items.len() as u64);
        for i in items {
            match i {
                Item::Layer(l) => {
                    self.num(1);
                    self.layer(p, l, around)
                }
                Item::Transition { tr, progress, a, b, matte, seed } => {
                    self.num(2);
                    let Transition { kind, dur, align, params, off: _, comp: _ /* Layer::comps */, others: _ } = tr;
                    text(self.out, kind);
                    if let Some(k) = plug_of(kind) {
                        self.plug(&k)
                    }
                    self.num(dur.0 as u64);
                    self.f32(*align);
                    let mut part = Part::default();
                    whole(self.out, params, &mut part);
                    self.part(&part);
                    if self.moment {
                        self.f32(*progress)
                    }
                    // flicker and leaks count from the start of the timeline; the clip decides where they begin
                    self.time(*t);
                    self.num(*seed);
                    for l in [a.as_ref(), b.as_ref(), matte.as_deref()] {
                        match l {
                            None => self.num(0),
                            Some(l) => {
                                self.num(1);
                                self.layer(p, l, around)
                            }
                        }
                    }
                }
            }
        }
    }
    /// A frame that is wanted.
    fn need(&mut self, p: &Plan, n: &Need) {
        // (the levels are those of the medium, which is in the identity)
        let Need { clip: _, media, path, stream, t, step, frame, speed, still, end, scale, decode, levels: _, view: _ /* wishes alone */ } = n;
        self.named(path);
        // (of a run of pictures the file that is seen: its source is another one as soon as any of them is)
        if self.moment && let Some(m) = p.project.media.get(media).filter(|m| files::of_run(m)) {
            match files::frame(m, *t, *step) {
                Some(f) => self.file(&f),
                None => self.no = Some(Unkeyed::ImageSequence),
            }
        }
        canon::write(self.out, decode);
        [*stream as u64, frame.0 as u64, speed.to_bits(), *still as u64, end.0 as u64, *scale as u64].into_iter().for_each(|v| self.num(v));
        self.time(*t);
        self.num(*step as i64 as u64);
    }
    fn layer(&mut self, p: &Plan, l: &Layer, around: Time) {
        let k = parts().clips.get(&l.clip, clip_part);
        self.layer_of(p, l, &k, around)
    }
    /// `k`: the part of its clip.
    fn layer_of(&mut self, p: &Plan, l: &Layer, k: &Part, around: Time) {
        let Layer { clip, media, stand_in: _ /* Need::path */, content, seq_t, local_t, opacity, blend, grade, graded, pipeline, src_space, near, woven, echoes, stages, comps, notes: _ /* warnings */, sharp: _ /* Plan::wishes */, mattes, kept_node, deep: depth } = l;
        self.part(k);
        let openfx = |p: &Part| p.plugs.iter().any(|x| x.starts_with(pn_model::plugins::OFX));
        let mut told = openfx(k) || comps.iter().any(|c| c.1.openfx()) || matches!(content, Content::Comp(c) if c.openfx());
        if k.moving && self.moment {
            moving(self.out, &clip.video, *local_t, around);
            for f in &clip.fx {
                moving(self.out, &f.params, *local_t, around);
                moving(self.out, &f.mask_params, *local_t, around)
            }
        }
        // what moves by itself (grain, shake) counts from the start of the content: it stays with the clip wherever that is
        self.time(*local_t);
        if self.moment {
            self.f32(*opacity)
        }
        self.num(*blend as u64);
        match media {
            None => self.num(0),
            Some(m) => {
                self.num(1);
                let k = parts().media.get(m, media_part);
                self.part(&k);
                if let Some(s) = &clip.stabilization {
                    self.file(&steady::place(s, m, clip.stream))
                }
            }
        }
        // what effects go by that was found in the recording
        let mut found: Vec<Outline> = vec![];
        let mut add = |f: &Effect| {
            for o in crate::fx::goes_by(f, clip.local_time(*seq_t)).into_iter().map(|o| mattes::of_clip(o, clip, media.as_deref())) {
                if !found.contains(&o) {
                    found.push(o)
                }
            }
        };
        clip.fx.iter().for_each(&mut add);
        if let Some(g) = grade.as_ref() {
            g.nodes.iter().filter(|n| n.kind == NodeType::Fx).for_each(|n| add(&Effect { params: n.params.clone(), ..Effect::new(0, &n.fx) }))
        }
        for o in &found {
            match depth.filter(|_| o.of == OutlineOf::Depth) {
                // (recorded: it is one of the frames that are wanted)
                Some((n, far)) => self.num(2 + 2 * n as u64 + far as u64),
                None => self.outline(p, l, o),
            }
        }
        // the frame processors of the system are another one with another system
        let v = schemas::clip_video();
        if clip.retime == RetimeMode::Ml {
            text(self.out, &crate::fx::ml::of_this_mac(pn_vision::apple::processor::Processor::Between))
        }
        if clip.video.i(v, pn_model::schemas::cv::UPSCALE, *local_t) > 0 && clip.video.i(v, pn_model::schemas::cv::UPSCALE_BY, *local_t) == 1 {
            text(self.out, &crate::fx::ml::of_this_mac(pn_vision::apple::processor::Processor::Enlarge))
        }
        let learned = |f: &Effect| f.kind == "detail_recovery" && f.params.find("method").is_some();
        if clip.fx.iter().any(learned) {
            self.num(pn_vision::nets::version(pn_vision::nets::For::Detail))
        }
        match grade {
            None => self.num(0),
            Some(g) => {
                self.num(1);
                // in the time of the clip that it belongs to, which is not always this one
                self.time(graded.1);
                let k = self.grade(g, graded.1, around);
                for o in &k.outlines {
                    self.outline(p, l, o)
                }
                if g.nodes.iter().any(|n| n.params.find("nr_net").is_some()) {
                    self.num(pn_vision::nets::version(pn_vision::nets::For::FilmNoise))
                }
                told |= openfx(&k)
            }
        }
        // (such a plug-in is told where its clip begins and how long it is)
        if told {
            let (from, dur) = crate::fx::told(p, l);
            self.num(from.0 as u64);
            self.num(dur.0 as u64)
        }
        let ColorPipeline { mode, lut, lut_input, lut_output, lut_mix, look, look_mix, hdr: _ /* above */, late_blue } = pipeline;
        canon::write(self.out, mode);
        self.named(lut);
        text(self.out, lut_input);
        text(self.out, lut_output);
        self.own_space(lut_input);
        self.own_space(lut_output);
        self.f32(*lut_mix);
        self.named(look);
        self.f32(*look_mix);
        if *late_blue {
            text(self.out, "late_blue")
        }
        if let Some(h) = p.above(l) {
            self.f32(h)
        }
        self.space(*src_space);
        match content {
            Content::Frame { need, blend } => {
                self.num(1);
                self.num(*need as u64);
                match blend {
                    None => self.num(0),
                    Some((n, mix)) => {
                        self.num(1 + *n as u64);
                        if self.moment {
                            self.f32(*mix)
                        }
                    }
                }
            }
            Content::Title => {
                self.num(2);
                self.title(p, clip);
                self.time(*seq_t - clip.life_run().0);
            }
            Content::Generator => {
                self.num(3);
                let (from, long) = clip.life_run();
                self.num(long.0 as u64);
                // counters show the time of the timeline and what is left of the clip
                self.time(*seq_t);
                self.time(from + long - *seq_t);
                let k = parts().titles.get(clip, title_part);
                self.part(&k);
                self.seen(files::fonts(self.fresh));
            }
            Content::Nested(n) => {
                self.num(4);
                self.plan(n)
            }
            Content::Adjustment => self.num(5),
            // (half floats all the way: not, bit for bit, what drawing it gives)
            Content::Kept(h) => {
                self.num(7);
                self.key(h.key);
                self.num(h.shown as u64)
            }
            Content::Comp(c) => {
                self.num(6);
                self.comp(p, c, around)
            }
            Content::Offline => self.no = Some(Unkeyed::Offline),
        }
        self.num(comps.len() as u64);
        for (id, c) in comps {
            // which effect it is of: the stack says in what order
            self.num(clip.fx.iter().position(|f| f.id == *id).map_or(0, |i| i as u64 + 1));
            self.comp(p, c, around)
        }
        self.num(near.len() as u64);
        near.iter().for_each(|(k, n)| {
            self.num(*k as i64 as u64);
            self.num(*n as u64)
        });
        self.num(woven.len() as u64);
        for w in woven {
            let Woven { need, later, top_first, how, near } = w;
            let near = near.map_or([0, 0], |(a, b)| [1 + a as u64, b as u64]);
            // (the first one is what there always was)
            let how = *how as u64;
            [*need as u64, *later as u64, *top_first as u64 | how << 1, near[0], near[1]].into_iter().for_each(|v| self.num(v));
        }
        self.num(echoes.len() as u64);
        for (k, e) in echoes {
            self.num(*k as i64 as u64);
            self.layer(p, e, around);
        }
        if let Some((_, h)) = kept_node {
            self.key(h.key)
        }
        // (a picture without any is called what it was)
        for (n, m) in mattes {
            self.num(grade.as_ref().and_then(|g| g.nodes.iter().position(|x| x.id == *n)).map_or(0, |i| i as u64 + 1));
            self.layer(p, m, around);
        }
        match stages {
            None => self.num(0),
            Some(Stages { node, convert, out }) => {
                self.num(1);
                self.space(*node);
                self.num(*convert as u64);
                match out {
                    OutStage::None => self.num(0),
                    OutStage::Drt => self.num(1),
                    OutStage::Convert => self.num(2),
                    OutStage::Lut { out } => {
                        self.num(3);
                        self.space(*out)
                    }
                }
            }
        }
    }
    /// A composition: its graph as it is evaluated now, the files it names, the layers it loads.
    fn comp(&mut self, p: &Plan, c: &comp::CompPlan, around: Time) {
        let mut b = vec![];
        c.write(self.moment, &mut b);
        self.num(b.len() as u64);
        self.out.extend(b);
        c.files().iter().for_each(|f| self.named(f));
        self.num(c.layers().count() as u64);
        for l in c.layers() {
            self.layer(p, l, around)
        }
    }
    fn part(&mut self, p: &Part) {
        self.key(p.key);
        for f in &p.files {
            self.file(f);
            if f.is_relative() && !self.ocio.is_empty() && let Some(f) = f.to_str().and_then(|f| crate::ocio::beside(self.ocio, f)) {
                self.file(&f)
            }
        }
        p.spaces.iter().for_each(|s| self.own_space(s));
        p.plugs.iter().for_each(|s| self.plug(s))
    }
    /// A plug-in by its name: what is drawn of it now.
    fn plug(&mut self, name: &str) {
        self.num(if name.starts_with(pn_model::plugins::OFX) { pn_media::ofx::stamp_of(name) } else { pn_model::plug::stamp_of(name) })
    }
    /// A colour space of one's own by its name: what it is made of.
    fn own_space(&mut self, name: &str) {
        if let Some(n) = pn_color::own::stamp_of(name) {
            self.num(n)
        }
    }
    fn grade(&mut self, g: &Arc<Grade>, t: Time, around: Time) -> Arc<Part> {
        let k = parts().grades.get(g, grade_part);
        self.part(&k);
        if k.moving && self.moment {
            for n in &g.nodes {
                moving(self.out, &n.params, t, around);
                n.windows.iter().for_each(|w| moving(self.out, &w.params, t, around))
            }
        }
        k
    }
    /// A title and what it makes room for (titles_place.rs).
    fn title(&mut self, p: &Plan, c: &Arc<Clip>) {
        let k = parts().titles.get(c, title_part);
        if c.runs.iter().any(|r| !r.image.is_empty()) {
            crate::titles::hold(k.files.iter())
        }
        self.part(&k);
        let (from, long) = c.life_run();
        self.num(long.0 as u64);
        self.num((c.key_origin - c.life.before).0 as u64);
        self.seen(files::fonts(self.fresh));
        for t in &p.seq.subs {
            let k = parts().tracks.get(t, style_part);
            self.part(&k);
            self.num(t.muted as u64);
            let own = t.clips.get(t.clips.partition_point(|x| x.start < c.start)).is_some_and(|x| x.id == c.id);
            self.num(own as u64);
            for x in t.clips[t.lower_bound(from)..].iter().take_while(|x| x.start < from + long) {
                let k = parts().titles.get(x, title_part);
                self.num(1);
                self.part(&k);
                [(x.start - from).0 as u64, x.dur.0 as u64, x.key_origin.0 as u64, x.enabled as u64]
                    .into_iter()
                    .for_each(|v| self.num(v));
            }
        }
    }
    /// The files with the outline of somebody around the frame that is shown (mattes.rs).
    fn outline(&mut self, p: &Plan, l: &Layer, o: &Outline) {
        let (Some(m), Content::Frame { need, .. }) = (&l.media, &l.content) else { return };
        let Some(o) = o.in_photo(m.id) else { return };
        let o = &*o;
        let (n, stream) = (&p.needs[*need], l.clip.stream);
        let rate = m.info.video.get(stream as usize).or(m.info.video.first()).map(|v| v.rate).filter(|r| r.num > 0);
        let Some(rate) = rate.filter(|_| pn_vision::mask::is_open(o) && self.moment) else {
            return self.file(&mattes::place(o, m, stream));
        };
        // pieces that hold the frame, or its neighbours where the media has no even rate
        let f = rate.to_frame(n.t) + n.step as i64;
        for o in pn_vision::mask::pieces(o, f - pn_vision::mask::PIECE, f + pn_vision::mask::PIECE) {
            self.file(&pn_vision::mask::file(m.pictured(), stream, &o))
        }
    }
}
/// The file that a LUT (or whatever else effects read) is in.
fn path_of(s: &str) -> Option<std::path::PathBuf> {
    match s.as_bytes() {
        [] => None,
        [b'~', b'/', ..] => Some(abs_path(s)),
        _ if s.starts_with("builtin:") || s.starts_with(pn_color::ocio::configs::SCHEME) => None,
        _ => Some(s.into()),
    }
}
fn plug_of(kind: &str) -> Option<String> {
    (kind.starts_with(pn_model::plug::PLUG) || kind.starts_with(pn_model::plugins::OFX)).then(|| kind.to_string())
}
// ------------------------------------------------------------------ parts that do not depend on the moment
fn clip_part(c: &Clip) -> Part {
    let Clip {
        id: _, // transitions begin their flicker with it
        link: _,
        kind,
        media: _,    // Layer::media
        sequence: _, // Content::Nested
        stream,
        angle: _, // the nested plan
        connected: _, // its place says it
        comp: _,  // Content::Comp
        runs: _,  // title_part
        name: _,
        enabled: _,  // which items there are
        off_with: _, // what is enabled with it
        label: _,
        flags: _, // marks for people
        note: _,
        role: _,    // which clips a picture of some roles has
        keys_go: _, // where keyframes go when the clip is edited
        keys_from: _, // and where they came from
        // where it is and what it shows there is evaluated: needs, opacity, local time
        start: _,
        dur: _,
        src_in: _,
        speed: _,
        reverse: _,
        freeze: _,
        preserve_pitch: _,
        retime,
        flow,
        remap: _,
        key_origin: _,
        video,
        fx,
        grade: _, // Layer::grade
        versions: _,
        group: _,      // Layer::grade
        by_frame,
        way,
        gen_params: _, // title_part
        generator,
        stabilization,
        audio: _,
        afx: _,
        channel_mode: _,
        channel_order: _,
        fade_in: _,
        fade_out: _, // opacity
        fade_in_part: _,
        fade_out_part: _,
        life: _, // Content
        head: _,
        tail: _, // items
        markers: _,
        data: _, // what its words are read from when they are
        words: _, // title_part
        others: _,
        hdrs_beside: _, // always empty: the grades have it
        looked: _, // what somebody looked at, never seen
        shares_beside: _, // always empty: `shared` has it
        angle_grade: _,
        input: _, // Layer::media
        burn: _, // what a render writes over it (titles of its own)
        grade_off: _, // Layer::grade, here and of the nested plan
        takes: _,
        shared: _, // its grade is that of the clip
        take: _, // what is in use is the clip itself
        conform_lock: _,
        by_ai: _,
        trims: _, // Layer::grade
    } = c;
    let (mut b, mut part) = (vec![], Part::default());
    canon::write(&mut b, kind);
    num(&mut b, *stream as u64);
    canon::write(&mut b, retime);
    if *flow != Flow::default() {
        text(&mut b, "flow");
        canon::write(&mut b, flow);
    }
    text(&mut b, generator);
    part.plugs.extend(plug_of(generator));
    // (an HTML graphic is drawn from its template as the library of graphics keeps it: by its note, which has the mark of all its files)
    if let Some(short) = generator.strip_prefix(pn_model::plugins::OGRAF) {
        part.files.push(pn_media::web::ograf::library().join(short).join(pn_media::web::ograf::NOTE));
    }
    canon::write(&mut b, stabilization);
    if *by_frame {
        text(&mut b, "by_frame");
    }
    if *way != 0 {
        text(&mut b, "way");
        num(&mut b, *way as u64)
    }
    still(&mut b, video, &mut part);
    num(&mut b, fx.len() as u64);
    for f in fx {
        let Effect { id: _, kind, enabled, params, comp: _ /* Layer::comps */, masks, mask_params, light } = f;
        text(&mut b, kind);
        part.plugs.extend(plug_of(kind));
        num(&mut b, *enabled as u64);
        still(&mut b, params, &mut part);
        canon::write(&mut b, masks);
        still(&mut b, mask_params, &mut part);
        num(&mut b, light.map_or(u64::MAX, |l| l.light.to_bits() as u64));
    }
    Part { key: Key::of(&b), ..part }
}
fn grade_part(g: &Grade) -> Part {
    let Grade { name: _, nodes, output, pipeline: _ /* Layer::pipeline */, off: _ /* its nodes say what is on */, layers, hdr_beside: _ /* always empty */ } = g;
    let (mut b, mut part) = (vec![], Part::default());
    num(&mut b, *output);
    num(&mut b, nodes.len() as u64);
    // (a grade that is drawn is flat: `edit::compound::flat`)
    if !layers.is_empty() {
        canon::write(&mut b, layers);
    }
    for n in nodes {
        let Node { id, kind, label: _, hides: _, color: _, enabled, held: _, pos: _, inputs, key_in, params, curves, windows, lut, lut_mix, fx, strokes, shapes, warp, shared: _, shared_at: _, locked: _, inside, output, late_blue: _ /* Layer::pipeline */ } = n;
        num(&mut b, *id);
        canon::write(&mut b, kind);
        num(&mut b, *enabled as u64);
        canon::write(&mut b, inputs);
        num(&mut b, *key_in);
        if *inside != 0 || *output != 0 {
            num(&mut b, *inside);
            num(&mut b, *output);
        }
        still(&mut b, params, &mut part);
        canon::write(&mut b, curves);
        // (what a node without them was called it is called)
        if !shapes.is_empty() || !warp.is_empty() {
            canon::write(&mut b, shapes);
            canon::write(&mut b, warp);
        }
        text(&mut b, lut);
        part.files.extend(path_of(lut));
        num(&mut b, lut_mix.to_bits() as u64);
        text(&mut b, fx);
        part.plugs.extend(plug_of(fx));
        canon::write(&mut b, strokes);
        num(&mut b, windows.len() as u64);
        for w in windows {
            let Window { id: _, kind, name: _, disabled, invert, op, params, points, shapes, outline, paint, on_picture, raw, pressed_beside: _ /* always empty: `paint` has it */ } = w;
            if !shapes.is_empty() {
                canon::write(&mut b, shapes)
            }
            canon::write(&mut b, kind);
            num(&mut b, *disabled as u64 | (*invert as u64) << 1);
            canon::write(&mut b, op);
            still(&mut b, params, &mut part);
            canon::write(&mut b, points);
            canon::write(&mut b, outline);
            if !paint.is_empty() {
                canon::write(&mut b, paint)
            }
            if *on_picture != 0.0 {
                num(&mut b, on_picture.to_bits() as u64)
            }
            canon::write(&mut b, raw);
            part.outlines.extend(outline.clone());
        }
    }
    Part { key: Key::of(&b), ..part }
}
fn media_part(m: &MediaItem) -> Part {
    let MediaItem {
        id: _,
        name: _,
        path: _, // Need::path
        info,
        bin: _,
        label: _,
        flags: _,
        rating: _,
        notes: _,
        keywords: _,
        mark_in: _,
        mark_out: _,
        sound_in: _,
        sound_out: _,
        color_space_override,
        range_override,
        exposure,
        pipeline: _, // Layer::pipeline
        channel_mode: _,
        channel_order: _,
        proxy_path: _, // Need::path
        order: _,
        transcripts: _,
        measured: _, // links: the values that they make
        seen: _,
        fields: _,
        good: _,
        limit: _, // the edits that respect it
        decode,
        original: _,
        original_in: _,
        photo: _, // of a photo that is in no album
        synced: _,
        offline: _, // Content::Offline
        proxy_gone: _, // Need::path, the recording then
        grades: _, // those of clips are in the clips
        default_grade: _,
        mattes: _, // where they lie is in the layers that they are
        grew: _, // what it became is in `info`
        growing: _, // what it holds now is in `info`
        by_ai: _, // what is said of it, never seen
        replaced: _, // `info` is what lies there
        eye_beside: _, fisheye_beside: _, fov_beside: _, curve_beside: _, processor_beside: _, // always empty: `decode` has them
        hdr_beside: _, // always empty: `pipeline` has it
        hdrs_beside: _, // always empty: the grades have it
        fisheye_set_aside: _, // of an opening: said in its notes
    } = m;
    let mut b = vec![];
    canon::write(&mut b, info);
    text(&mut b, color_space_override);
    canon::write(&mut b, range_override);
    num(&mut b, exposure.to_bits() as u64);
    canon::write(&mut b, decode);
    Part { key: Key::of(&b), ..Part::default() }
}
fn title_part(c: &Clip) -> Part {
    let (mut b, mut part) = (vec![], Part::default());
    whole(&mut b, &c.gen_params, &mut part);
    // the words of a caption and when they light up; letters that look different
    canon::write(&mut b, &c.words);
    canon::write(&mut b, &c.runs);
    part.files.extend(c.runs.iter().filter(|r| !r.image.is_empty()).map(|r| r.image.as_str().into()));
    Part { key: Key::of(&b), ..part }
}
fn style_part(t: &Track) -> Part {
    let (mut b, mut part) = (vec![], Part::default());
    whole(&mut b, &t.style, &mut part);
    Part { key: Key::of(&b), ..part }
}
// ------------------------------------------------------------------ parameters
/// Parameters without keyframes; of the others, which they are.
fn still(b: &mut Vec<u8>, s: &ParamSet, part: &mut Part) {
    part.files.extend(s.iter().filter_map(|p| p.text.as_deref().and_then(path_of)));
    part.spaces.extend(s.iter().filter(|p| matches!(&*p.id, "in_space" | "out_space")).filter_map(|p| p.text.as_deref().filter(|t| !t.is_empty()).map(str::to_string)));
    values(b, s, part)
}
fn values(b: &mut Vec<u8>, s: &ParamSet, part: &mut Part) {
    num(b, s.iter().count() as u64);
    for p in s.iter() {
        let ParamValue { id, comps, v, keys, around, text: t, axes } = p;
        text(b, id);
        num(b, *comps as u64 | (s.is_off(id) as u64) << 8);
        canon::write(b, t);
        match keys.as_ref().filter(|k| !k.is_empty()) {
            None => v.iter().for_each(|x| num(b, x.to_bits() as u64)),
            Some(_) => {
                num(b, u64::MAX);
                num(b, (around.before as u64) << 8 | around.after as u64);
                part.moving = true;
                // axes of their own: what stands still of them, the others where they move
                for (c, l) in axes.iter().flat_map(|a| a.iter().enumerate()) {
                    num(b, u64::MAX - 1);
                    if l.is_empty() {
                        num(b, v[c].to_bits() as u64)
                    }
                }
            }
        }
    }
}
/// Parameters that are read at other times too: with all their keyframes.
fn whole(b: &mut Vec<u8>, s: &ParamSet, part: &mut Part) {
    // letters are no files
    part.files.extend(s.iter().filter_map(|p| p.text.as_deref().filter(|t| t.starts_with(['/', '~'])).and_then(path_of)));
    values(b, s, part);
    for p in s.iter() {
        let Some(k) = &p.keys else { continue };
        for k in lists(p, k) {
            num(b, k.len() as u64);
            k.iter().for_each(|k| keyframe(b, k));
        }
    }
}
/// The lists of keyframes that decide what it is: that of the whole, or those of its axes.
fn lists<'a>(p: &'a ParamValue, whole: &'a [Keyframe]) -> Vec<&'a [Keyframe]> {
    match &p.axes {
        Some(a) => a.iter().map(Vec::as_slice).collect(),
        None => vec![whole],
    }
}
/// The keyframes that decide what parameters are from `t - around` to `t + around`.
fn moving(b: &mut Vec<u8>, s: &ParamSet, t: Time, around: Time) {
    for p in s.iter() {
        let Some(k) = p.keys.as_ref().filter(|k| !k.is_empty()) else { continue };
        match &p.axes {
            None => moving_list(b, k, p.around, t, around),
            Some(a) => a.iter().filter(|l| !l.is_empty()).for_each(|l| moving_list(b, l, p.around, t, around)),
        }
    }
}
fn moving_list(b: &mut Vec<u8>, k: &[Keyframe], again: pn_model::Around, t: Time, around: Time) {
    let (lo, hi) = (t - around, t + around);
    let outside = k.first().is_some_and(|x| lo < x.t) && again.before != Again::Stay || k.last().is_some_and(|x| hi > x.t) && again.after != Again::Stay;
    if outside {
        // (what is repeated comes from all of them)
        num(b, t.0 as u64);
        k.iter().for_each(|x| keyframe(b, x));
        return;
    }
    let before = k[..k.partition_point(|x| x.t <= lo)].iter().rev().find(|x| !x.off);
    let after = k[k.partition_point(|x| x.t <= hi)..].iter().find(|x| !x.off);
    let inside = k[k.partition_point(|x| x.t <= lo)..k.partition_point(|x| x.t <= hi)].iter().filter(|x| !x.off);
    let mut n = 0;
    for x in before.into_iter().chain(inside).chain(after) {
        keyframe(b, x);
        n += 1;
    }
    if n == 0 {
        // all are disabled: the first stands for the value
        keyframe(b, &k[0])
    }
    num(b, n);
}
fn keyframe(b: &mut Vec<u8>, k: &Keyframe) {
    // (whether it is a look at axes says nothing about the picture)
    let Keyframe { t, v, interp, ease, off, h, gathered: _ } = k;
    num(b, t.0 as u64);
    v.iter().chain(ease).chain(h.as_flattened()).for_each(|x| num(b, x.to_bits() as u64));
    num(b, (*interp as u64) << 1 | *off as u64);
}
