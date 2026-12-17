//! Picture analysis that looks at what the footage shows: tracking, stabilisation, masks, quality, people, text. The measuring is in `pn_vision`;
//! here is what it is asked about (clips, windows, times) and what its results are written into.
use super::*;
use pn_media::VideoSource;
use pn_model::edit as ed;
use pn_vision::frames::{Ctl, View};
use pn_render::lies::{Lies, Shows};
use pn_vision::geom::{self, P2, Region};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

mod attach;
mod covering;
mod letters;
mod played;
mod face;
pub(super) mod film;
mod lens;
pub(super) mod lips;
pub mod live;
mod best;
pub(super) mod look;
pub(super) use look::clap_of;
pub(super) use mask::flow;
pub(super) use mask::in_photos as masks_of_photos;
mod mask;
pub(super) mod mend;
pub(super) mod privacy;
pub use privacy::tile_at as review_tile;
mod dolly;
pub(super) mod front;
mod screen;
mod stabilize;
mod solve;
mod track;
mod wipe;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "motion_track", title: "Track motion", zh: "运动跟踪", core: false, ro: false, destr: false, idem: true, ops: &["run", "point", "planar", "clear", "features", "frame_mode", "node", "attach", "surface", "camera"],
            desc: "Follows what moves in the picture. op=run(target: window:5, model=region|planar|point, direction=forward|backward|both, at?, range=clip|frame, from?, to?, write:[position, scale, rotation, perspective], points?) makes a grade window follow what is under it at `at` (default: playhead) and writes keyframes of track_pos, track_scale, track_rotation, with planar also of track_shear and track_persp; keys outside the tracked frames stay, so a bad stretch is tracked again from a good frame. region = cloud of features (position, scale, rotation) ; planar = the same with perspective, for flat things ; point = the window's center, or one or two `points` (two also give scale and rotation). leave_out: places [x, y, radius] where no feature of the region counts (what moves on its own; they go where the region goes), add: places [x, y] that are features besides. Cancelling keeps the frames done (partial=false: nothing is written). The result lists frames that are weak or lost. ; point(clip, points, at?, direction, every?) where points of the picture go ; planar(clip, points: outline of a flat thing, at?, direction, every?) its corners over time (screens, signs) ; clear(target) removes tracking. ; features(target, at?, model?, leave_out?, add?) where the features lie that the window would be followed by: look at them, then run without those that are wrong ; frame_mode(target, at, center? [x, y], factor?, angle?) corrects the track in one frame: where the middle of the window is there, how large and how turned it is against how it was drawn; a key of the track, the other frames that were measured stay. node(target: comp:5/7 or an effect with outlines fx:88 (one of a track or of the timeline follows clip, else the footage at `at`), clip?, points? outline of what it lies on, else its own | patterns: places that are followed one by one and make one motion (four: a corner_pin lies on them), motion?, occluder?, adapt?, at?, direction?) a mask, shape, plane, corner_pin, transform or merge node of a composition follows the footage of its loader; steady=true: a transform takes the motion out instead ; point and planar with export {position|x|y|rotation|scale: address} write the track into any parameters ; occluder: what lies in front, an outline or a mask node comp:5/8 that moves ; motion = translation, similarity, affine or perspective ; adapt: a pattern follows its look as that changes (default), in every frame whatever it becomes, or never ; attach(clip, points: one place or an outline | target: a window or an effect with outlines that follows something already, follower: the title or graphic, offset?, scale?, rotate?, occlude?) writes position, zoom and rotation of another clip so that it stays on something that moves ; surface(target: fx:88 of type surface, or a clip that gets one; points: its four corners at at; from?, to?) follows something that bends (cloth, a page) as a mesh: the graphic of the effect (fx op=graphic) lies on it, hidden by what covers it ; camera(target: comp:5, or a camera node comp:5/7 of it, clip?, from?, to?, fov?, lens?, leave_out?) solves the way, the field of view and the distortion of the camera that shot the footage of the loader, finds the ground, and makes a camera with keys, the points it was solved by and a scene over the footage (a camera that is named gets the keys alone). Cameras that others solved come in with comp op=import_3d.",
            schema: || obj(json!({"target": st("window:<id>; fx:<id> with outlines."), "clip": st("Clip for point and planar."), "follower": st("attach: the clip that moves along."), "offset": nums("attach: x, y pixels beside its place."), "scale": boolean("attach: it grows with the thing (default true)."), "rotate": boolean("attach: it turns with the thing (default true)."), "occlude": boolean("attach: it is hidden where the thing is lost."), "loader": st("Loader node whose media is tracked, when a composition has several."), "model": en(&["region", "planar", "point"], "What is followed (default region)."), "direction": en(&["forward", "backward", "both"], "From `at` (default both)."), "at": time_s(), "range": en(&["clip", "frame"], "Whole clip, or one frame on."), "from": time_s(), "to": time_s(), "write": strs("Parts to write: position, scale, rotation, perspective (default: all that is measured)."), "points": pairs("Places in the picture: x, y from 0 to 1 of the frame, top left first."), "patterns": pairs("node: places that are followed one by one."), "motion": en(&["translation", "similarity", "affine", "perspective"], "What is measured (node, planar)."), "occluder": json!({"type": ["array", "string"], "description": "What lies in front: an outline [[x, y], ...], or a mask node comp:5/8."}), "adapt": en(&["change", "every", "never"], "When a pattern takes the look of what it is on (default change)."), "steady": boolean("node: take the motion out."), "export": free("Parameters a track is written into: {position|x|y|rotation|scale: address}."), "every": int("List every n-th frame (default: about 60 rows)."), "fov": num("camera: field of view of the height in degrees, when it is known."), "lens": boolean("camera: the lens may bend lines (default true)."), "leave_out": json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}}, "description": "run, features: places [x, y, radius] without features; radius in heights of the frame (default 0.015)."}), "add": pairs("run, features: features besides."), "center": nums("frame_mode: x, y of the window in that frame."), "factor": num("frame_mode: size against how it was drawn."), "angle": num("frame_mode: degrees against how it was drawn."), "partial": boolean("Keep what was tracked when cancelled (default true)."), "timeline": tl_s()})), run: track::run }.into(),
        D { name: "stabilize", title: "Stabilise", zh: "画面稳定", core: false, ro: false, destr: false, idem: true, ops: &["analyze", "set", "remove", "get", "reframe", "dolly", "screen"],
            desc: "op=dolly(clips) makes a dolly zoom: while the camera comes or goes the picture is made larger, so that whoever is in it stays as large as they are and what is behind them seems to move. op=screen(clips, zoom=1.8): in a recording of a screen the picture comes closer to where somebody types, points or opens something, goes on to the next place, and away when nothing happens or a page changes. Takes camera shake out of clips. op=analyze(clips, mode=similarity|translation|perspective|gyro, smooth?, lock?, max_zoom?, zoom_mode?, rolling_shutter?, strength?, zoom?, handles?) measures the camera and switches it on; what was measured before is used again unless again=true ; set(clips, the same values) changes how without measuring ; get(clips) shake before and after (px of a 1080-line picture), zoom, uncovered frames ; remove(clips). mode=gyro takes the turns that the camera recorded (Sony, DJI, GoPro, Insta360, telephones, a .gcsv beside the file), with its lens and rolling shutter, compares them with the picture (agrees, sync_ms, focal_mm in the result) and refuses a file without them or whose picture moves otherwise; mode=perforations holds a scan of film still by the holes along its edges (the scan has to show them: overscan), shifts alone, locked unless lock=false says otherwise: what the camera did stays, what the scanner did goes; focal (mm, of a picture 36 mm wide; 0 = the file's) and sync (ms, or auto) say it where the file does not. smooth: 0 = a path of stills and even moves, seconds = keep everything slower ; lock = hold still as far as the crop allows ; max_zoom = largest crop ; strength 0..100 and zoom (0 = automatic) are the clip parameters stab_strength and stab_zoom and can be keyed. reframe(clips, subject=auto|face|person|salient or point:[x, y] with at: what is there is followed, margin?, max_zoom?, pan?, tilt?, step?, aspect?) keys position and zoom so that the subject stays in the timeline's frame and says how much of it is seen (subject_visible, subject_in_safe_area, subject_larger_than_frame: shares 0..1); aspect (9:16, 1:1, ...) is checked against the timeline, media_analyze(op=reframe) proposes frames of other shapes.",
            schema: || obj(json!({"clips": clips_s(), "mode": en(&["similarity", "translation", "perspective", "gyro", "perforations"], "Motion that is corrected (default similarity: shift, size, angle; of a camera on a gimbal, DJI Osmo Pocket and the drones, translation: the shift alone), the turns that the camera recorded, or the holes of scanned film."), "focal": num("gyro: mm of a picture 36 mm wide; 0 = as the file says."), "sync": st("gyro: how late the readings are in ms, or auto."), "smooth": num("0 = cinematic path, else seconds."), "lock": boolean("Tripod."), "max_zoom": num("1.01..3, default 1.2."), "zoom_mode": en(&["static", "adaptive"], "One zoom per shot, or as needed."), "rolling_shutter": st("auto (measured), off, or the readout time in ms."), "strength": num("0..100 %."), "zoom": num("0 = automatic. screen: how many times as close at most, 1.1 to 4 (default 1.8)."), "handles": dur_s("Measured before and after the used part (default 1 s)."), "again": boolean("Measure again."), "margin": num("reframe: space around the subject, 0..0.45 (default 0.08)."), "subject": en(&["auto", "face", "person", "salient"], "reframe: what it is about."), "point": nums("reframe: x, y from 0 to 1 of the frame."), "at": time_s(), "pan": boolean("reframe: may move sideways."), "tilt": boolean("reframe: may move up and down."), "step": int("reframe: look at every n-th frame."), "aspect": st("reframe: shape the timeline is expected to have, width:height."), "timeline": tl_s()})), run: stabilize::run }.into(),
        D { name: "lens", title: "Lens correction", zh: "镜头校正", core: false, ro: false, destr: false, idem: true, ops: &["analyze", "save", "apply", "list"],
            desc: "What a lens does to a picture, taken back. op=analyze(clips, at?) looks for long edges in the picture (at a time, without one at three places of the clip) and sets distort and distort_edge (its second term, for a wave: barrel in the middle, less or pincushion at the corners; param_set of the clip) so that they are straight; it says how many edges agree and how far they bend before and after, as shares of the height, and refuses where nothing in the picture is long and straight ; save(clip, name?) keeps what the clip has (distort, distort_edge, and the fringes of its effect chromatic_correction) as a profile of the lens that its file names (camera, lens, focal length) ; apply(clips) gives every clip the profile of the lens its file names: the same lens, of the same camera where both name one, and the nearest focal length within a tenth, the last that was kept of several; note says where a file names a zoom and not its length. A profile keeps the size and the rate of its recording: where the camera takes another part of its sensor for those of the clip the profile is fitted to it (Nikon Z f), and where nobody knows note says so ; list(text?) profiles ; library(op=remove, restore, export, import, keys) is for these too. Corrections that a raw file brings along are made when it is developed (raw_lens of its media).",
            schema: || obj(json!({"clips": clips_s(), "clip": st("Clip."), "at": time_s(), "name": st("Name of the profile."), "text": st("Filter."), "timeline": tl_s()})), run: lens::run }.into(),
        D { name: "mask", title: "Outline windows", zh: "轮廓窗口", core: false, ro: false, destr: false, idem: true, ops: &["object", "cut_out", "wipe", "paint", "paint_clear", "make", "list", "remove", "add", "set", "delete", "place", "get"],
            desc: "Finds people and things and follows their outline. op=cut_out(clip, above?, edge?, color?) shows nothing of a clip but who or what is in it, so that what lies below is seen around it; where nothing lies below (or above=true) a copy of the clip on the track above is cut out, and what is put between them is behind the subject ; object(clip, subject=people|each_person|objects|depth, at?, point?, from?, to?, handles?, target?, shape?) segments every frame and returns the subjects with a picture of the frame `at`; point picks the one that is there (without subject: a person, else a thing); text picks what is called so (person, dog, car: the words of the classifier of the system, and everyday Chinese words). subject=sky finds the sky (what the effect sky needs; with target a window of a node), by what every place and its surroundings look like. subject=depth makes the depth of the clip instead, a guess from its pictures (bright is near): what effects that go by it need (depth, focus, haze, lens_blur with focus=depth), and with target a window that is the nearer the more of a node (matte_clean, matte_clip say which distances). With target (node:<clip>/<node>) the node gets an outline window per subject: the node then works on that person or thing only (invert, softness, opacity, combine as for every window; at most 4 in a grade). A node of a group (node:<group>/<node> or group:<id>, no clip needed) gets one that follows the subjects of each of its clips. shape=circle|linear makes a plain window around it instead, with keyframes. wipe(target: transition:14.head, subject?, point?, at?) lets what passes the frame at the end of the clip before wipe it: the transition that is there becomes an image wipe (matte_wipe) whose picture says when the thing has left a place for the last time; the picture lies beside the project in Wipes and in the pool. The mask itself is a file in the cache, made from what the window says: paint(target: window:5, points [[x,y],...], radius? heights of the frame, soft? 0..1, erase?, at, from?, to?) mends the mask of an outline window with a brush, in the frame `at` or in every frame from..to, where the stroke goes along with the mask; paint_clear(target, at?) takes strokes away ; make(clip, or target of a group; subject=depth|sky|faces) makes the ones that are not on this Mac, and what effects of the clip go by (depth, sky, faces, people and things, surfaces); with again=true also those that are there and that an earlier version found, as this one finds them (of a clip, or of one node: target), and undo brings the old ones back ; list(clip) windows with their state (missing; earlier: an earlier version found it, make with again=true finds it as this one does), and mask files ; remove(files). Outlines in which one effect works (target fx:88), or inside of which a clip is seen (target clip:12: the effect 'mask' of the clip), 0..1 of the picture of the clip: add(target, shape=ellipse|rectangle|path|face, points? [[x,y],...] or [{p, in, out, feather}], smooth?, op_with?, invert?, opacity?, feather? [inside, outside] px@1080, expand? px@1080 wider, below 0 narrower, enabled?, point?, at?); face is found in the pictures of the clip and followed (the largest, or the one at point at at) ; set(target, shape: id, points?, expand?, key? keyed at at, ...) ; delete(target, shape: id) ; place(target, values: track_pos, track_scale, track_rotation, opacity 0..1; key? at at) moves all of them ; get(target). motion_track op=node target=fx:88 makes them follow the picture.",
            schema: || obj(json!({"clip": st("Clip."), "subject": en(&["people", "each_person", "objects", "depth", "sky", "faces"], "Everybody in one mask, one mask per person, one per thing, how near everything is (guessed), the sky, or (make) the points of faces (default people)."), "text": st("object: what is to be found, by its name."), "radius": num("paint: half the width of the brush, heights of the frame (default 0.02)."), "pressure": nums("paint: how hard its points were pressed, 0..1: how wide it is there."), "soft": num("paint: soft share of it, 0..1 (default 0.5)."), "flow": num("paint: how much of it one stroke makes, 0.01..1 (default 1)."), "erase": boolean("paint: takes away."), "to_edges": boolean("paint: the stroke stops at edges of the picture."), "at": time_s(), "point": nums("x, y from 0 to 1 of the frame."), "from": time_s(), "to": time_s(), "handles": dur_s("Analysed before and after (default 0)."), "edge": num("cut_out: how wide an edge is around it, with a shadow, as a sticker has (pixels of a 1080-line picture; 0: none)."), "color": st("cut_out: of the edge (default white)."), "above": boolean("cut_out: a copy on the track above is cut out, and the clip stays as it is (default: where nothing lies below it)."), "target": st("Node that gets the window."), "shape": st("Window of a node: outline (default), circle, linear; of an effect: ellipse, rectangle, path, face, or the id of an outline."), "points": json!({"type": "array", "items": {"type": ["array", "object"]}, "description": "Outline: [x, y], or {p, in, out, feather}."}), "smooth": boolean("Smooth handles through the points."), "op_with": en(&["add", "subtract", "intersect", "exclude"], "How an outline joins those before it."), "invert": boolean("Invert."), "opacity": num("0..1"), "feather": nums("Soft band inside, outside (px@1080)."), "expand": num("Wider, below 0 narrower (px@1080)."), "enabled": boolean("The outline has an effect."), "key": boolean("Keep the points as a keyed state at at."), "values": free("op=place."), "size": int("Longest side of the masks, default 960."), "again": boolean("make: also where the masks are there: those of an earlier version are found as this one finds them, in one step that undo takes back."), "files": strs("Mask files."), "timeline": tl_s()})), run: mask::run }.into(),
    ]
}
/// The picture of a photo, upright, as it is seen without its grade.
pub(super) fn picture_of_photo(m: &Arc<MediaItem>, side: u32) -> Result<pn_vision::frames::Picture> {
    let f = Footage::seen(m, 0)?;
    pn_vision::frames::grab(&f.src, 0, &pn_vision::frames::Want::picture(side, f.view()))?.picture.with_context(|| format!("'{}' has no picture", m.name))
}
/// Points as [[x, y], …].
pub(super) fn pairs(d: &str) -> Value {
    json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}}, "description": d})
}
fn points(a: &Args, k: &str) -> Result<Vec<P2>> {
    a.list(k)
        .iter()
        .map(|p| {
            let v: Vec<f64> = p.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
            ensure!(
                v.len() == 2 && v.iter().all(|x| (-1.0..=2.0).contains(x)),
                "{k}: each point is [x, y] in fractions of the frame, got {p}"
            );
            Ok([v[0], v[1]])
        })
        .collect()
}
fn round(v: f64, digits: i32) -> f64 {
    let k = 10f64.powi(digits);
    (v * k).round() / k
}

// ------------------------------------------------------------------ footage
/// A media file as analysis sees it.
#[derive(Clone)]
struct Footage {
    media: Arc<MediaItem>,
    stream: u32,
    src: Arc<dyn VideoSource>,
}
impl Footage {
    /// Its own decoder: the one of the viewer keeps its place.
    fn open(m: &Arc<MediaItem>, stream: u32) -> Result<Footage> {
        ensure!(m.info.has_video() && !m.info.is_still(), "'{}' has no moving picture", m.name);
        Footage::seen(m, stream)
    }
    /// A photo too: for what is found in every picture by itself.
    fn seen(m: &Arc<MediaItem>, stream: u32) -> Result<Footage> {
        ensure!(m.info.has_video(), "'{}' has no picture", m.name);
        ensure!(!m.offline, "'{}' is offline; relink it with media_relink", m.name);
        let o = pn_media::OpenOptions { downscale: 0, decode: m.source(), ..Default::default() };
        let src = pn_media::open_video(std::path::Path::new(&m.path), stream, o).with_context(|| m.path.clone())?;
        ensure!(src.frame_count() > 0, "'{}' has no frames", m.name);
        let f = Footage { media: m.clone(), stream, src: pn_vision::frames::of_media(src, m) };
        f.same()?;
        Ok(f)
    }
    /// What is measured is kept under the stamp of the item: it has to be of that recording.
    fn same(&self) -> Result<()> {
        ensure!(pn_media::still(std::path::Path::new(&self.media.path), &self.media.info), "'{}' was replaced while it was looked at; nothing was kept, ask again", self.media.name);
        Ok(())
    }
    fn stream_info(&self) -> &VideoStream {
        self.media.info.video.get(self.stream as usize).unwrap_or(&self.media.info.video[0])
    }
    fn rate(&self) -> FrameRate {
        self.src.info().rate
    }
    fn fps(&self) -> f64 {
        self.rate().fps().max(1.0)
    }
    fn space(&self) -> pn_color::ColorSpace {
        pn_color::space(self.media.color_space())
    }
    fn view(&self) -> View {
        View::Display(self.space())
    }
    /// Size of the upright picture, as the renderer sees it.
    fn size(&self) -> (f64, f64) {
        let v = self.stream_info();
        (v.width.max(1) as f64, v.height.max(1) as f64)
    }
    /// Seconds in the source of a frame.
    fn secs(&self, frame: i64) -> f64 {
        round(self.src.frame_pts(frame.clamp(0, self.src.frame_count() - 1)).secs(), 4)
    }
    fn at(&self, frame: i64) -> Value {
        json!({"s": self.secs(frame), "f": frame})
    }
    /// First and last frame, with the end as the time after the last frame.
    fn span(&self, first: i64, last: i64) -> Value {
        json!({"start": self.secs(first), "end": round(self.secs(last) + 1.0 / self.fps(), 4), "first": first, "last": last})
    }
    /// Sampling step for things that change `per_second` times a second.
    fn step(&self, a: &Args, per_second: f64) -> u32 {
        a.u32("step").unwrap_or_else(|| 1.max((self.fps() / per_second).round() as u32))
    }
    /// Frames of a range of source time.
    fn frames(&self, from: Time, to: Time) -> (i64, i64) {
        let a = self.src.frame_at(from.max(Time::ZERO));
        (a, self.src.frame_at((to - Time(1)).max(from)).max(a))
    }
}
/// Why a clip cannot be looked at.
fn without_footage(k: ClipKind) -> &'static str {
    match k {
        ClipKind::Compound => "is a compound clip: what moves in it is in the clips of its own timeline; open that and work there",
        ClipKind::Multicam => "is a multicam clip: what moves in it is in the clips of its angles; open its timeline and work there",
        ClipKind::Adjustment => "is an adjustment clip: it has no picture of its own, it changes what is below; work on the clip below",
        ClipKind::Title => "is a title: there is no camera footage in it",
        _ => "is a generator: there is no camera footage in it",
    }
}
/// A clip of footage on a timeline.
#[derive(Clone)]
struct Shot {
    seq: SequenceRef,
    clip: ClipRef,
    f: Footage,
    /// What it shows, frame by frame: timeline time, key time, source frame.
    shows: Vec<(Time, Time, i64)>,
    /// Frames of the source that are mixed with those (pictures between two): number of the shown frame, source frame.
    mixed: Vec<(usize, i64)>,
    /// The clip as the renderer draws it, and where its pictures lie, by the time on the timeline: what was asked is kept.
    /// None: it is footage inside of something, and lies in the frame by itself.
    drawn: Option<Arc<pn_render::lies::Alone>>,
    lie: Arc<Mutex<HashMap<Time, Option<Arc<Lies>>>>>,
}
impl Shot {
    fn open(app: &App, seq: &SequenceRef, id: Id) -> Result<Shot> {
        Shot::of(app, seq, id, Footage::open)
    }
    /// A clip of a photo too.
    fn seen(app: &App, seq: &SequenceRef, id: Id) -> Result<Shot> {
        Shot::of(app, seq, id, Footage::seen)
    }
    fn of(app: &App, seq: &SequenceRef, id: Id, open: fn(&Arc<MediaItem>, u32) -> Result<Footage>) -> Result<Shot> {
        let clip = seq.clip(id).cloned().with_context(|| format!("no clip:{id} in timeline '{}'", seq.name))?;
        ensure!(clip.kind == ClipKind::Media, "clip:{id} {}", without_footage(clip.kind));
        ensure!(seq.video.iter().any(|t| t.index_of(id).is_some()), "clip:{id} is not on a video track");
        let p = app.begun();
        let m = p.read_by(&clip).with_context(|| format!("media:{} of clip:{id} is missing", clip.media))?;
        let f = open(&m, clip.stream)?;
        let shows: Vec<_> = pn_vision::keys::clip_frames(&clip, seq.rate, f.src.as_ref())
            .into_iter()
            .map(|(key, frame)| (key - clip.key_origin + clip.start, key, frame))
            .collect();
        ensure!(!shows.is_empty(), "clip:{id} is empty");
        let drawn = pn_render::lies::Alone::of(&p, seq, id).with_context(|| format!("clip:{id} is not on a video track"))?;
        Ok(Shot { seq: seq.clone(), clip, f, shows, mixed: vec![], drawn: Some(Arc::new(drawn)), lie: Default::default() })
    }
    /// Everything that comes to the screen of a clip, as the renderer draws it: also what the transitions at both of its ends show of it before it begins and behind its end, what is mixed with its
    /// frames, what its echoes look back at; and the pictures of a compound clip, of an angle and of a composition as if they were recordings. Who has to know who is seen asks here, and nowhere else.
    fn whole(app: &App, seq: &SequenceRef, id: Id) -> Result<Shot> {
        let clip = seq.clip(id).cloned().with_context(|| format!("no clip:{id} in timeline '{}'", seq.name))?;
        let p = app.begun();
        let drawn = pn_render::lies::Alone::of(&p, seq, id).with_context(|| format!("clip:{id} is not on a video track"))?;
        let f = match clip.kind {
            ClipKind::Media => {
                let m = p.read_by(&clip).with_context(|| format!("media:{} of clip:{id} is missing", clip.media))?;
                Footage::seen(&m, clip.stream)?
            }
            ClipKind::Compound | ClipKind::Multicam | ClipKind::Comp => played::of(app, &p, seq, &clip)?,
            k => bail!("clip:{id} {}", without_footage(k)),
        };
        let last = f.src.frame_count() - 1;
        let inner = p.seq(clip.sequence).filter(|_| matches!(clip.kind, ClipKind::Compound | ClipKind::Multicam)).map(|s| s.frames());
        let first = *drawn.frames.start();
        let mut all: BTreeMap<Time, (Time, i64, Option<i64>, Option<Lies>)> = BTreeMap::new();
        for n in drawn.frames.clone() {
            for m in drawn.at(n) {
                let at = |x: (Time, i32)| (f.src.frame_at(x.0) + x.1 as i64).clamp(0, last);
                let (frame, other) = match (m.shows, &inner) {
                    (Shows::Recording { .. }, Some(even)) => (p.shown(&clip, TrackKind::Video, m.t).frame(even), None),
                    (Shows::Recording { at: a, other }, None) => (at(a), other.map(at).filter(|o| *o != at(a))),
                    (Shows::Timeline(k), _) => (k, None),
                    (Shows::Made, _) => (seq.rate.to_frame(m.t) - first, None),
                };
                let frame = frame.clamp(0, last);
                all.entry(m.t).or_insert_with(|| (m.key, frame, other, m.lies(frame)));
            }
        }
        ensure!(!all.is_empty(), "clip:{id} is empty");
        let mixed = all.values().enumerate().filter_map(|(i, x)| Some((i, x.2?))).collect();
        let lie = all.iter_mut().map(|(t, x)| (*t, x.3.take().map(Arc::new))).collect();
        let shows = all.into_iter().map(|(t, x)| (t, x.0, x.1)).collect();
        Ok(Shot { seq: seq.clone(), clip, f, shows, mixed, drawn: Some(Arc::new(drawn)), lie: Arc::new(Mutex::new(lie)) })
    }
    /// Source frames it uses.
    fn used(&self) -> (i64, i64) {
        let v = self.shows.iter().map(|s| s.2).chain(self.mixed.iter().map(|m| m.1));
        (v.clone().min().unwrap_or(0), v.max().unwrap_or(0))
    }
    /// The frames of the source that lie between the first and the last that it shows, whatever the rate of its timeline is.
    fn within(&self, p: &Project) -> (i64, i64) {
        let (mut first, mut last) = self.used();
        let own = matches!(self.clip.kind, ClipKind::Media | ClipKind::Compound | ClipKind::Multicam);
        if let Some(e) = own.then(|| pn_model::looked::edges(p, &self.seq, self.clip.id)).flatten() {
            let at = e.map(|t| self.f.src.frame_at(t));
            (first, last) = (first.min(at[0]), last.max(at[1]))
        }
        (first, last)
    }
    /// The times of every so manieth frame of the source from one to another, as `pn_model::looked` keeps them. Nobody comes and goes between two that are close to each other.
    fn parts(&self, first: i64, last: i64, step: u32) -> Vec<[Time; 2]> {
        let end = self.f.src.frame_count();
        let at = |i: i64| match self.clip.kind {
            ClipKind::Comp => self.seq.rate.from_frame(self.drawn.as_ref().map_or(0, |d| *d.frames.start()) + i) - self.clip.start + self.clip.key_origin,
            _ if i <= 0 => Time::ZERO.min(self.f.src.frame_pts(0)),
            _ if i >= end => Time::MAX,
            _ => self.f.src.frame_pts(i),
        };
        if step <= 1 || step as f64 / self.f.fps() <= pn_model::looked::CLOSE.secs() + 1e-9 {
            return vec![[at(first), at(last + 1)]];
        }
        (first..=last).step_by(step as usize).map(|i| [at(i), at(i + 1)]).collect()
    }
    /// The frames of the source that are seen in the shown frame of this number: it, and the one that is mixed with it.
    fn frames_of(&self, i: usize) -> impl Iterator<Item = i64> + use<> {
        let other = self.mixed.binary_search_by_key(&i, |m| m.0).ok().map(|k| self.mixed[k].1);
        std::iter::once(self.shows[i].2).chain(other)
    }
    /// Number of the shown frame at a time argument. Without one: the playhead when it is in the clip, else the first frame.
    fn index(&self, app: &App, a: &Args, k: &str) -> Result<usize> {
        let given = a.time(k, app, &self.seq)?;
        let t = given.unwrap_or_else(|| app.playhead(&self.seq));
        if !self.clip.contains(t) {
            ensure!(
                given.is_none(),
                "{k}: {} is outside clip:{} ({} to {})",
                tc(&self.seq, t),
                self.clip.id,
                tc(&self.seq, self.clip.start),
                tc(&self.seq, self.clip.end())
            );
            return Ok(0);
        }
        Ok(self.shows.partition_point(|s| s.0 <= t).saturating_sub(1))
    }
    /// Shown frames named by `from` and `to` (the whole clip without them).
    fn range(&self, app: &App, a: &Args) -> Result<(usize, usize)> {
        let last = self.shows.len() - 1;
        let (from, to) = crate::there::range_of_clip(app, a, &self.seq, &self.clip)?;
        let first = from.map_or(0, |t| self.shows.partition_point(|s| s.0 < t).min(last));
        let end = to.map_or(last, |t| self.shows.partition_point(|s| s.0 < t).saturating_sub(1));
        ensure!(first <= end, "from and to leave no frame of clip:{}", self.clip.id);
        Ok((first, end))
    }
    /// Where its picture lies in the frame that is shown as number `i`, as the renderer has it. None: nothing of it is seen there.
    fn lies(&self, i: usize) -> Option<Arc<Lies>> {
        let (t, _, frame) = self.shows[i];
        if let Some(x) = self.lie.lock().get(&t) {
            return x.clone();
        }
        let x = self.drawn.as_ref().and_then(|d| d.at(self.seq.rate.to_frame(t)).into_iter().next()).and_then(|m| m.lies(frame)).map(Arc::new);
        self.lie.lock().insert(t, x.clone());
        x
    }
    /// The same where one matrix does not say it all: a lens that is straightened, the rows of a shutter, a view of everything around.
    fn bent(&self, i: usize) -> Option<Arc<Lies>> {
        self.lies(i).filter(|l| !l.plain())
    }
    /// The way from the timeline's frame into the source frame shown as number `i`, for many places.
    fn way(&self, i: usize) -> Way {
        Way { bent: self.bent(i), m: self.to_source(i) }
    }
    /// Point of the timeline's frame (0..1) -> point of the source frame shown as number `i`.
    fn at_source(&self, i: usize, p: P2) -> P2 {
        self.way(i).source(p)
    }
    /// And back.
    fn at_frame(&self, i: usize, q: P2) -> P2 {
        self.bent(i).and_then(|l| l.frame(q)).unwrap_or_else(|| geom::apply(&geom::inverse(&self.to_source(i)), q))
    }
    /// Where what lies about a box of the frame (left, top, right, bottom) at `at` lies at `i`, when it went so in the source: exact in its corners, also through a lens.
    fn went(&self, at: usize, i: usize, m: &geom::Mat3, [l, t, r, b]: [f64; 4]) -> geom::Mat3 {
        if self.bent(at).is_some() || self.bent(i).is_some() {
            // (a place without width says nothing about how large something becomes)
            let (x, y) = ((0.01 - (r - l)).max(0.0) * 0.5, (0.01 - (b - t)).max(0.0) * 0.5);
            let from = [[l - x, t - y], [r + x, t - y], [r + x, b + y], [l - x, b + y]];
            let to = from.map(|p| self.at_frame(i, geom::apply(m, self.at_source(at, p))));
            if let Some(m) = pn_vision::stabilize::four(&from, &to).filter(geom::is_finite) {
                return m;
            }
        }
        geom::compose(&geom::inverse(&self.to_source(i)), &geom::compose(m, &self.to_source(at)))
    }
    /// Point of the timeline's frame (0..1) -> point of the source frame shown as number `i`: transform, scaling and stabilisation of the clip, in one matrix. A lens is no matrix: what has a place asks
    /// `at_source`, `at_frame` and `went`.
    fn to_source(&self, i: usize) -> geom::Mat3 {
        let (_, key, frame) = self.shows[i];
        if pn_model::links::linked(&self.clip) || self.clip.kind != ClipKind::Media {
            return self.lies(i).map_or(geom::Mat3::ID, |l| l.matrix());
        }
        let (sw, sh) = self.f.size();
        let (w, h) = (self.seq.width.max(1), self.seq.height.max(1));
        let g = pn_render::geometry(&self.clip, key, sw, sh, &self.seq, w, h);
        let steady = pn_render::steady::to_source(&self.clip, Some(&self.f.media), key, frame);
        let sized = pn_render::sizing::to_picture(&self.clip, key, &self.seq, sw, sh).map_or(g.inv, |m| m.mul(&g.inv));
        geom::compose(&steady, &sized.mul(&geom::scaling(w as f64, h as f64)))
    }
    /// A place in the timeline's frame, as a region of the source frame shown as number `i`.
    fn region(&self, r: &Region, i: usize) -> Region {
        if *r == Region::Full {
            return Region::Full;
        }
        let (w, h) = (self.seq.width.max(1) as f64, self.seq.height.max(1) as f64);
        Region::Polygon(r.outline_px(w, h).iter().map(|p| self.at_source(i, [p[0] / w, p[1] / h])).collect())
    }
    fn aspect(&self) -> f64 {
        self.seq.width.max(1) as f64 / self.seq.height.max(1) as f64
    }
    fn time(&self, i: usize) -> Value {
        time_json(&self.seq, self.shows[i].0)
    }
}
/// From places of the frame (0..1) to those of the picture that a clip shows there.
#[derive(Clone)]
struct Way {
    bent: Option<Arc<Lies>>,
    m: geom::Mat3,
}
impl Way {
    fn source(&self, p: P2) -> P2 {
        self.bent.as_ref().and_then(|l| l.source(p)).unwrap_or_else(|| geom::apply(&self.m, p))
    }
}
/// Progress and cancellation of one part of a command, by the share of the work it is.
struct Part<'a> {
    c: &'a Ctx<'a>,
    what: String,
    from: f64,
    to: f64,
}
/// Shares of parts of so much work each: a long clip counts for more than a short one, so that the time left is what it says.
fn shares(work: impl IntoIterator<Item = f64>) -> Vec<(f64, f64)> {
    let v: Vec<f64> = work.into_iter().map(|w| w.max(1e-9)).collect();
    let all: f64 = v.iter().sum();
    let mut at = 0.0;
    v.iter()
        .map(|w| {
            let from = at;
            at += w / all;
            (from, at.min(1.0))
        })
        .collect()
}
/// The same for clips of a timeline, by the time they show.
fn clip_shares(seq: &Sequence, clips: &[Id]) -> Vec<(f64, f64)> {
    shares(clips.iter().map(|i| seq.clip(*i).map_or(1.0, |c| c.source_span().secs())))
}
impl Part<'_> {
    fn report(&self, x: f64) {
        (self.c.progress)(self.from + (self.to - self.from) * x.clamp(0.0, 1.0), &self.what)
    }
    /// Runs a measurement.
    fn run<R>(&self, f: impl FnOnce(&Ctl) -> Result<R>) -> Result<R> {
        f(&Ctl { progress: &|x| self.report(x), cancelled: &|| (self.c.cancelled)() })
    }
    /// The second of two steps of one part: `from` to `to` of its progress.
    fn step<R>(&self, from: f64, to: f64, f: impl FnOnce(&Ctl) -> Result<R>) -> Result<R> {
        f(&Ctl { progress: &|x| self.report(from + (to - from) * x), cancelled: &|| (self.c.cancelled)() })
    }
}
/// A stretch of footage to look at: media, or the part of it a clip shows.
struct Stretch {
    f: Footage,
    first: i64,
    last: i64,
    clip: Option<ClipRef>,
    /// Key time and source frame of everything shown.
    at: Vec<(Time, i64)>,
}
impl Stretch {
    fn name(&self) -> Value {
        let mut o = json!({"media": mid(self.f.media.id), "name": self.f.media.name, "range": self.f.span(self.first, self.last)});
        if let Some(c) = &self.clip {
            o["clip"] = json!(cid(c.id))
        }
        o
    }
}
/// What `ids` (whole, or `from` to `to` in source seconds) and `clips` name.
fn footage(app: &App, a: &Args) -> Result<Vec<Stretch>> {
    let p = app.project();
    let mut out = vec![];
    for v in a.list("ids") {
        let id = id_of(&v).with_context(|| format!("ids: cannot read {v} as a media id"))?;
        let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
        let f = Footage::open(m, 0)?;
        let (from, to) = crate::there::range_of_media(a, m, f.rate())?;
        let (from, to) = (from.unwrap_or(Time::ZERO), to.unwrap_or(Time(i64::MAX / 4)));
        ensure!(from < to, "from must be before to");
        let (first, last) = f.frames(from, to);
        let zero = f.src.frame_pts(first);
        let at = (first..=last).map(|i| (f.src.frame_pts(i) - zero, i)).collect();
        out.push(Stretch { f, first, last, clip: None, at })
    }
    if a.get("clips").is_some() {
        let seq = app.seq(a)?;
        for id in a.need_clips("clips", app, &seq)? {
            let s = Shot::open(app, &seq, id)?;
            let (first, last) = s.used();
            let mut clip = Clip::clone(&s.clip);
            seq.spell_out(&mut clip);
            out.push(Stretch { first, last, clip: Some(clip.into()), at: s.shows.iter().map(|x| (x.1, x.2)).collect(), f: s.f })
        }
    }
    ensure!(!out.is_empty(), "give ids (media:7, …) or clips");
    Ok(out)
}
