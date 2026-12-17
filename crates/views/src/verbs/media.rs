//! Media, bins, looks (ui-spec 7.2 Document, media) and the object verbs of what the browser shows. Everything that touches disks runs as a task.
use crate::notes::read::Against;
use super::acts;
use crate::browser::pool::{ResetView, Reveal, ShowColour};
use crate::browser::{FilesTaken, catalog::smart};
use crate::objects::*;
use crate::session::{Page, Session};
use crate::tasks::{Task, TaskState};
use parking_lot::Mutex;
use pn_base::Id;
use pn_commands::{Ctx, bound::Here};
use pn_engine::natives;
use pn_model::*;
use pn_ui::prelude::{CmdPhase, Id as WidgetId, OpenPanel, PanelChoice, PopupOpts, SavePanel, Side, TextField, Ticket, Toast, ToastKind, Ui, rect, tr, trf};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What an open panel is for.
#[derive(Clone, Debug)]
enum Ask {
    /// Into a bin; whether numbered pictures are one clip.
    Import(Id, Arc<std::sync::atomic::AtomicBool>),
    Relink(Vec<Id>),
    RelinkOne(Id),
    Proxy(Id),
    Lut,
    Interchange,
    /// Metadata of Dolby Vision.
    Dolby,
    Subtitles,
    /// A corrected document of what is said in this recording.
    Transcript(Id),
    /// A bin from a file, into this bin.
    Bin(Id),
    /// A list of metadata.
    Metadata,
    /// A folder that is watched, into this bin.
    Watched(Id),
    /// A template of titles and compositions, for the library.
    Template,
    Favourite,
    Sounds,
    CopyTo,
    Ingest,
    /// Where what was picked of the photo library is copied to.
    Photos(pn_ui::core::Picked),
    /// A screenplay whose lines are looked for in the takes.
    Script,
    /// The folder that a live switcher recorded.
    Switcher,
    /// A catalogue or presets of Lightroom; or where the photos of this catalogue are.
    Moved(Option<PathBuf>),
    /// What photos are written into while one photographs.
    Follow,
    /// Folders of the cameras' own recordings, for a multicam timeline.
    Originals(Id),
}
/// What happens when background work is done.
#[derive(Clone, Debug)]
pub enum After {
    Nothing,
    /// Say what was assumed, or left out.
    Told,
    /// Say how many words of a transcript were corrected.
    Corrected,
    /// Select what was imported.
    Imported(Vec<Obj>),
    /// What was imported on its way to the timeline: sound that nothing here decodes is said.
    Heard,
    /// The same of photos: what was picked lies where it was put until it is copied.
    Picked(Vec<Obj>, pn_ui::core::Picked),
    /// Select the bins that came in the file of that name, and say what did not.
    Bins(String),
    /// Say how many clips a timeline got at its cuts.
    Scenes,
    /// Say the start timecode that the sound gave each item, what was not read, and why one was not kept.
    Timecode,
    Proxies,
    Transcodes,
    /// LUTs are out of the library: their keys, for taking it back.
    LutsRemoved(Vec<String>),
    /// What a checksum list says of its folder.
    Verified,
    /// A volume went out, or why it stays.
    Ejected(Box<pn_engine::files::Volume>),
    /// A file took the place of an item: what is different is said.
    Relinked(Id),
    /// A document of that name was read: what came otherwise, or not at all, is said.
    Read(String),
    /// A draft was looked at: its media in other folders are asked about, then it is read.
    Draft(String),
    /// A document of that name was written: what is in it otherwise, or not at all, is said.
    Written(String, Against),
    /// Say the key that Find the key heard, how sure it is and where it was set.
    Key,
}
struct Done {
    after: After,
    out: Result<Value, String>,
    /// The project that it was started for.
    here: Here,
}
/// What is used of the media of a project, and how often.
pub struct Uses {
    of: ProjectRef,
    pub parts: std::collections::BTreeMap<Id, pn_engine::carry::needs::MediaUse>,
    pub counts: std::collections::HashMap<Id, u32>,
}
impl Uses {
    /// Counted again only when the project changed.
    pub fn now(s: &mut Session) -> Arc<Uses> {
        if let Some(u) = s.media.uses.as_ref().filter(|u| Arc::ptr_eq(&u.of, &s.f.p)) {
            return u.clone();
        }
        let of = s.f.p.clone();
        let u = Arc::new(Uses { parts: pn_engine::carry::needs::uses(&of, &[]), counts: pn_model::use_counts(&of), of });
        s.media.uses = Some(u.clone());
        u
    }
}
#[derive(Default)]
pub struct State {
    connected: bool,
    /// Folder that is looked at for changes (with everything below).
    watched: Arc<Mutex<(String, bool)>>,
    /// Bin that new things go into: the one the pool shows.
    pub bin: Id,
    /// Folder the file view shows.
    pub folder: PathBuf,
    /// Where `media.ingest` copies to and how it checks.
    pub copy_to: PathBuf,
    /// Further places, which each get a copy of their own.
    pub copy_also: Vec<PathBuf>,
    pub verify: pn_engine::hash::Verify,
    /// The button that adds a place was pressed (header tools have no session).
    add: std::rc::Rc<std::cell::Cell<bool>>,
    asks: Vec<(Ask, Ticket<Vec<PathBuf>>, Here)>,
    /// The picker of the photo library is open.
    photos: Option<(Ticket<pn_ui::core::Picked>, Here)>,
    /// Folders that a person named for what is offline: the list of it looks through them.
    pub chosen: Option<Vec<PathBuf>>,
    /// The command, and the bin (or the recording) that is saved.
    saves: Vec<(&'static str, Id, Ticket<Option<PathBuf>>, Here)>,
    done: Arc<Mutex<Vec<Done>>>,
    /// Copying that is under way.
    pub copying: Option<Task>,
    /// Importing that is under way: shown in the header of the pool.
    pub importing: Option<Task>,
    /// The first pictures of the numbered stills that came last, and the bin they came to: `media.asOneClip` makes clips of them.
    alike: Option<(Vec<String>, Id, Here)>,
    /// Proxies and transcodes are attached when they are rendered.
    /// Since when, proxies, transcodes, and of which project.
    poll: Option<(Instant, bool, bool, Here)>,
    note: Option<(Vec<Obj>, String)>,
    /// LUT whose Why is open.
    why: Option<String>,
    /// The pool shows the manual order.
    pub manual: bool,
    /// What is looked for in the pool.
    pub sought: crate::viewer::seen::Sought,
    /// Items in automatic and smart bins.
    pub automatic: Arc<std::collections::HashMap<Id, usize>>,
    /// What is used of every media item, as it was counted last.
    pub uses: Option<Arc<Uses>>,
    /// Volumes that are being ejected.
    pub ejecting: Vec<String>,
    /// Sections of the library as they are shown, for moving items inside them.
    pub sections: Arc<Vec<Vec<Obj>>>,
    /// What was taken out of the library, for `⌘Z`.
    pub taken: super::taken::Taken,
}
impl State {
    pub fn ask(&self) -> std::rc::Rc<std::cell::Cell<bool>> {
        self.add.clone()
    }
    /// A template that is asked for; a file that something is kept in.
    pub fn ask_template(&mut self, t: Ticket<Vec<PathBuf>>, here: Here) {
        self.asks.push((Ask::Template, t, here));
    }
    pub fn save_as(&mut self, cmd: &'static str, of: Id, t: Ticket<Option<PathBuf>>, here: Here) {
        self.saves.push((cmd, of, t, here));
    }
    pub fn asked(&self) -> bool {
        self.add.take()
    }
}
const NOTE: WidgetId = WidgetId(0x6d65_6469_6100_0002);
const WHY: WidgetId = WidgetId(0x6d65_6469_6100_0003);

/// Disks that come and go and files that appear in the folder that is shown are seen without anybody moving the mouse: asked for on a thread,
/// drawn again only when something is different.
fn watch(s: &Session) {
    let (app, folder) = (Arc::downgrade(&s.app), s.media.watched.clone());
    pn_base::sys::spawn("pounce.places", pn_base::sys::Qos::Utility, move || {
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let Some(app) = app.upgrade() else { return };
            let files = &app.engine.files;
            let _ = files.volumes();
            let (dir, deep) = folder.lock().clone();
            if !dir.is_empty() {
                let _ = files.list(&dir, deep);
            }
        }
    });
}
/// The folder that is shown.
pub fn watch_folder(s: &Session, dir: &str, deep: bool) {
    let mut w = s.media.watched.lock();
    if w.0 != dir || w.1 != deep {
        *w = (dir.into(), deep);
    }
}
/// Once per frame.
pub fn update(s: &mut Session, ui: &mut Ui) {
    if !s.media.connected {
        s.media.connected = true;
        let e = &s.app.engine;
        let w = ui.waker();
        e.thumbs.on_ready(move || w.wake());
        let w = ui.waker();
        e.files.on_change(move || w.wake());
        let w = ui.waker();
        e.looks.on_change(move || w.wake());
        watch(s);
        s.media.verify = pn_engine::hash::Verify::parse(ui.persist.get("browser/verify").unwrap_or("xxh64")).unwrap_or_default();
        s.media.copy_to = ui.persist.get("browser/copy_to").map(PathBuf::from).unwrap_or_default();
        s.media.copy_also = ui.persist.get("browser/copy_also").map(|t| t.split('\n').filter(|x| !x.is_empty()).map(PathBuf::from).collect()).unwrap_or_default();
    }
    s.app.engine.thumbs.set_quiet(s.f.playing || s.app.engine.source.is_playing());
    asks(s, ui);
    finished(s, ui);
    crate::ingest_presets::frame(s, ui);
    crate::scenes::frame(s, ui);
    crate::best_takes::frame(s, ui);
    crate::scenes::update(s, ui);
    poll(s, ui);
    note(s, ui);
    why(s, ui);
    let media = s.ids(Kind::Media);
    let files = files(s);
    let some = |on: bool, why: &'static str| if on { Ok(()) } else { Err(tr(why).text) };
    let any = !media.is_empty();
    for id in ["media.scenes", "media.proxyRemove", "media.transcode", "timeline.fromMedia"] {
        ui.cmds.enable(id, some(any, "reason.no_source"));
    }
    ui.cmds.enable("media.rate", some(any, "reason.no_source"));
    for id in ["media.renewSound", "media.ltc"] {
        ui.cmds.enable(id, some(media.iter().any(|i| sounds(s, *i)), "reason.no_media_sound"));
    }
    ui.cmds.enable("media.conform", some(!conformable(s).is_empty(), if any { "reason.no_other_rate" } else { "reason.no_source" }));
    let marked = media.iter().any(|i| s.f.p.media.get(i).is_some_and(|m| m.mark_in.is_some() || m.mark_out.is_some()));
    let shots = subclip_clips(s);
    ui.cmds.enable("media.subclip", some(marked || media.is_empty() && !shots.is_empty(), if any { "cut.no_range" } else { "reason.no_source" }));
    ui.cmds.enable("media.subclipLift", some(media.iter().any(|i| s.f.p.media.get(i).is_some_and(|m| m.limit.is_some())), "reason.no_subclip"));
    ui.cmds.enable("bin.save", some(own_bin(s).is_some(), "reason.no_bin"));
    ui.cmds.enable("bin.window", some(!bins_meant(s).is_empty(), "reason.no_bin"));
    // (while it looks into them it says nothing: the frame does not wait)
    if let Some(on) = s.app.engine.watched.any() {
        ui.cmds.set_on("media.watch", on)
    }
    for id in ["media.importList", "media.exportList"] {
        ui.cmds.enable(id, some(!s.f.p.media.is_empty(), "reason.no_media"));
    }
    for (id, order) in [("reel.name", "name"), ("reel.timecode", "timecode"), ("reel.camera", "camera"), ("reel.duration", "duration")] {
        ui.cmds.enable(id, some(!s.f.p.media.is_empty(), "reason.no_media"));
        let shown = s.source.reel.as_ref().is_some_and(|r| r.order == order && Some(r.bin) == reel_bin(s));
        ui.cmds.set_on(id, shown);
    }
    ui.cmds.enable("media.proxyAttach", some(media.len() == 1, "reason.one_media"));
    ui.cmds.enable("media.proxies", some(any || s.f.p.media.values().any(|m| needs_proxy(m)), "reason.no_proxy_needed"));
    let sounds = media.iter().any(|i| s.f.p.media.get(i).is_some_and(|m| m.info.has_audio()));
    let said = media.iter().any(|i| s.f.p.media.get(i).is_some_and(|m| !m.transcripts.is_empty()));
    ui.cmds.enable("media.openObjects", some(media.len() == 1 && sounds, if media.len() == 1 { "reason.no_media_sound" } else { "reason.one_media" }));
    ui.cmds.enable("media.takes", some(said, "reason.no_words"));
    ui.cmds.enable("media.listen", some(sounds, "reason.no_sound"));
    ui.cmds.enable("media.relink", some(!s.f.p.media.is_empty(), "reason.no_media"));
    super::eject::update(s, ui);
    ui.cmds.enable("media.asOneClip", some(s.media.alike.as_ref().is_some_and(|a| a.2.is(&s.app.engine.doc)), "reason.no_numbered"));
    ui.cmds.enable("media.ingest", some(!files.is_empty(), "reason.no_files"));
    let preset = crate::ingest_presets::chosen(ui).is_some();
    let card = !crate::ingest_presets::cards(s).is_empty();
    ui.cmds.enable("media.ingestCard", some(card && preset, if card { "reason.no_ingest_preset" } else { "reason.no_card" }));
    ui.cmds.enable("media.verifyCopies", some(listed(s).is_some(), "reason.no_list"));
    ui.cmds.enable("media.show", some(shown_paths(s).next().is_some(), "reason.nothing_selected"));
    let tl = some(s.seq().is_some(), "reason.no_timeline");
    for id in ["timeline.save", "timeline.dolbyImport", "subtitle.import", "subtitle.save"] {
        ui.cmds.enable(id, tl);
    }
    let dolby = s.seq().is_some_and(|q| q.dolby.is_some());
    ui.cmds.enable("timeline.dolbySave", if s.seq().is_none() { tl } else { some(dolby, "reason.no_dolby") });
    ui.cmds.enable("subtitle.ofFile", if s.seq().is_none() { tl } else { some(with_words(s).is_some(), "reason.no_subtitles_inside") });
    let heard = s.seq().is_some_and(|q| q.audio.iter().any(|t| !t.muted && t.clips.iter().any(|c| c.enabled)));
    ui.cmds.enable("timeline.turnover", if s.seq().is_none() { tl } else { some(heard, "reason.no_sound_heard") });
    // a shot folder holds every shot of the timeline, each by a name of its own (vfx op=name); looked at when the project changes
    thread_local! { static NAMED: std::cell::Cell<(u64, Id, bool)> = const { std::cell::Cell::new((u64::MAX, 0, false)) } }
    let at = (s.f.rev, s.seq().map_or(0, |q| q.id));
    let named = match NAMED.get() {
        (r, q, n) if (r, q) == at => n,
        _ => {
            let n = s.seq().is_some_and(|q| {
                let shots = q.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Media && s.f.p.media.get(&c.media).is_some_and(|m| !m.info.is_still()));
                let names: Vec<String> = shots.map(|c| c.name.trim().to_lowercase()).collect();
                !names.is_empty() && names.iter().all(|n| !n.is_empty()) && names.iter().collect::<std::collections::HashSet<_>>().len() == names.len()
            });
            NAMED.set((at.0, at.1, n));
            n
        }
    };
    ui.cmds.enable("timeline.shotFolder", if s.seq().is_none() { tl } else { some(named, "reason.shots_unnamed") });
    // the object verbs know more than "nothing selected" here
    let v = s.subjects();
    if v.first().is_some_and(|o| matches!(o.kind(), Kind::File | Kind::Bin | Kind::Media | Kind::Lut | Kind::Preset | Kind::Timeline)) {
        for id in OWN_VERBS {
            // (on the Photo page some of them mean the photo in the viewer)
            let r = if crate::photo_keys::subjects(s, id) == v { available(s, id, &v) } else { Ok(()) };
            ui.cmds.enable(id, r.as_ref().map(|_| ()).map_err(|e| e.as_str()));
        }
    }
}
fn sounds(s: &Session, media: Id) -> bool {
    s.f.p.media.get(&media).is_some_and(|m| m.info.has_audio() && !m.offline)
}
/// The rate that footage is played at: that of the open timeline, else that of new ones.
fn conform_rate(s: &Session) -> pn_base::FrameRate {
    s.seq().map_or(s.f.p.default_rate, |q| q.rate)
}
/// Footage of another rate than the timeline has.
struct Conform {
    addr: String,
    clip: bool,
    /// Seconds of it in one second, frame by frame.
    pace: f64,
    /// It is played so already.
    played: bool,
}
/// Media items that are chosen, else recordings among the clips.
fn conformable(s: &Session) -> Vec<Conform> {
    let rate = conform_rate(s);
    let pace = |m: &MediaItem| m.pace_at(Some(rate));
    let other = |m: &MediaItem| m.info.container != "image_sequence" && !m.info.is_still() && m.info.video.first().is_some_and(|v| v.rate.num > 0 && (v.rate.fps() / rate.fps() - 1.0).abs() > 1e-3);
    let media = s.ids(Kind::Media);
    if !media.is_empty() {
        let one = |i: &Id| s.f.p.media.get(i).filter(|m| other(m)).map(|m| Conform { addr: format!("media:{i}"), clip: false, pace: pace(m), played: m.decode.conform == Some(rate) });
        return media.iter().filter_map(one).collect();
    }
    let one = |c: ClipRef| {
        let m = s.f.p.media.get(&c.media).filter(|m| other(m))?;
        let k = pace(m);
        Some(Conform { addr: format!("clip:{}", c.id), clip: true, pace: k, played: (c.speed / k - 1.0).abs() < 1e-6 })
    };
    subclip_clips(s).into_iter().filter_map(one).collect()
}
/// The recordings among the clips that are meant; a picture and the sound linked to it are one.
fn subclip_clips(s: &Session) -> Vec<ClipRef> {
    let mut seen = std::collections::HashSet::new();
    s.target_clips().into_iter().filter(|c| c.kind == ClipKind::Media && (c.link == 0 || seen.insert((c.link, c.media)))).collect()
}
fn needs_proxy(m: &MediaItem) -> bool {
    m.info.has_video() && !m.info.is_still() && m.proxy().is_empty()
}
fn files(s: &Session) -> Vec<String> {
    s.sel.iter().filter_map(|o| if let Obj::File(f) = o { Some(f.to_string()) } else { None }).collect()
}
/// What "Show in Finder" shows.
fn shown_paths(s: &Session) -> impl Iterator<Item = String> {
    s.sel
        .iter()
        .filter_map(|o| match o {
            Obj::Media(i) => s.f.p.media.get(i).map(|m| m.path.clone()),
            Obj::File(f) if !f.contains("://") => Some(f.to_string()),
            Obj::Lut(f) if !f.starts_with("builtin:") => Some(f.to_string()),
            Obj::Preset(p) => p.strip_prefix(crate::favourites::GRADE).map(str::to_string),
            Obj::Clip(i) => {
                let c = s.clip_ref(*i)?;
                s.f.p.media.get(&c.media).map(|m| m.path.clone())
            }
            _ => None,
        })
}
/// Finder files that no panel took are imported (7.7: drop files anywhere).
pub fn dropped(s: &mut Session, ui: &mut Ui) {
    let taken = !ui.drain::<FilesTaken>().is_empty();
    let all = ui.screen();
    let Some(f) = ui.files_over(all).filter(|_| !taken) else { return };
    let name = crate::browser::catalog::bin_name(&s.f.p, None, s.media.bin);
    let text = trf("browser.import_n", &[("n", &f.paths.len().to_string()), ("bin", &name)]);
    ui.drag_plate(&text, false);
    if f.dropped {
        let v = f.paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let bin = s.media.bin;
        import(s, ui, v, bin);
    }
}
/// The media that is meant (of a clip that is chosen, or a media item) and holds subtitles that are text, with the clip.
fn with_words(s: &Session) -> Option<(Id, Option<Id>)> {
    s.seq()?;
    let says = |m: &Id| s.f.p.media.get(m).is_some_and(|m| m.info.meta.get("subtitles").is_some_and(|t| t.split(", ").any(|x| !["pgs", "vobsub", "dvbsub"].iter().any(|p| x.contains(p)))));
    // (asked in every frame: the chosen clips are those that were found once for this choice, not searched for one by one)
    let picked = s.picked();
    let clips = picked.clips.iter().map(|c| (c.1.media, Some(c.1.id)));
    clips.chain(s.ids(Kind::Media).into_iter().map(|m| (m, None))).find(|x| says(&x.0))
}
const TIMELINES: [&str; 7] = ["edl", "fcpxml", "fcpxmld", "xml", "otio", "aaf", "ale"];
const SUBTITLES: [&str; 11] = ["srt", "vtt", "ass", "ssa", "ttml", "dfxp", "itt", "imsc", "scc", "stl", "ebuttd"];
const LUTS: [&str; 11] = pn_color::lut_text::FILES;
const BINS: [&str; 1] = ["pouncebin"];
/// Import files of any kind: media and bins into a bin, LUTs into the library, timelines and subtitles through interchange.
pub fn import(s: &mut Session, ui: &mut Ui, paths: Vec<String>, bin: Id) {
    import_as(s, ui, paths, bin, false)
}
/// `run`: numbered pictures are one clip.
fn import_as(s: &mut Session, ui: &mut Ui, paths: Vec<String>, bin: Id, run: bool) {
    let ext = |p: &String| pn_base::file_ext(p).to_ascii_lowercase();
    let (luts, rest): (Vec<String>, Vec<String>) = paths.into_iter().partition(|p| LUTS.contains(&ext(p).as_str()));
    let (bins, rest): (Vec<String>, Vec<String>) = rest.into_iter().partition(|p| BINS.contains(&ext(p).as_str()));
    let (docs, media): (Vec<String>, Vec<String>) = rest.into_iter().partition(|p| document(p));
    if !luts.is_empty() {
        let label = format!("{} · {}", ui.cmds.label("lut.import"), luts.len());
        background(s, ui, &label, "lut", "lut", json!({"op": "import", "paths": luts}));
        s.app.engine.looks.refresh(&s.f.p);
    }
    for d in docs {
        interchange(s, ui, d);
    }
    for b in bins {
        import_bin(s, ui, b, bin);
    }
    if media.is_empty() {
        return;
    }
    for f in media.iter().take(64) {
        let p = std::path::Path::new(f);
        been(ui, if p.is_dir() { p } else { p.parent().unwrap_or(p) });
    }
    let what = if media.len() == 1 { pn_base::file_name(&media[0]).to_string() } else { trf("browser.n_files", &[("n", &media.len().to_string())]) };
    let label = format!("{} · {what}", ui.cmds.label("media.import"));
    // how many files are in the folders is known when they were read
    let step = if media.iter().any(|p| std::path::Path::new(p).is_dir()) { format!("{} · {}", ui.cmds.label("media.import"), trf("browser.n_files", &[("n", "{n}")])) } else { label.clone() };
    let mut a = json!({"paths": media, "label": step});
    if bin != 0 {
        a["bin"] = json!(format!("bin:{bin}"));
    }
    if run {
        a["as_sequence"] = json!(true);
    }
    let after = After::Imported(s.sel.to_vec());
    s.media.importing = Some(background_then(s, ui, &label, "import", "media_import", a, after));
}
/// No medium: a timeline, captions, a draft, the project of another program.
pub fn document(path: &str) -> bool {
    let (ext, p) = (pn_base::file_ext(path).to_ascii_lowercase(), std::path::Path::new(path));
    TIMELINES.contains(&ext.as_str()) || SUBTITLES.contains(&ext.as_str()) || natives::draft(p).is_some() || natives::lies(p)
}
fn import_bin(s: &mut Session, ui: &mut Ui, path: String, parent: Id) {
    let label = format!("{} · {}", ui.cmds.label("bin.import"), pn_base::file_stem(&path));
    let mut a = json!({"op": "import", "path": &path, "label": label});
    if parent != 0 {
        a["parent"] = json!(format!("bin:{parent}"));
    }
    let name = pn_base::file_name(&path).to_string();
    background_then(s, ui, &label, "import", "bin_file", a, After::Bins(name));
}
/// The folders that a question names one by one.
const NAMED: usize = 6;
/// A draft says where its media lie: those outside of its folder are linked when the person says so.
fn draft(s: &mut Session, ui: &mut Ui, path: String, out: &Value) {
    let folders: Vec<String> = out["outside"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    if folders.is_empty() {
        return read(s, ui, path, vec![]);
    }
    let name = pn_base::file_name(&path).to_string();
    let mut list: Vec<String> = folders.iter().take(NAMED).map(|f| pn_base::with_tilde(f)).collect();
    if folders.len() > NAMED {
        list.push(format!("(+{})", folders.len() - NAMED));
    }
    let other = path.clone();
    s.win.ask.push_back(crate::win::Ask {
        key: "draft.outside",
        secret: String::new(),
        title: trf("draft.outside", &[("name", &name)]),
        body: format!("{}\n{}", tr("draft.outside_body").text, list.join("\n")),
        safe: tr("draft.leave").text.into(),
        proceed: tr("draft.link").text.into(),
        then: Box::new(move |s, ui| read(s, ui, path, folders)),
        otherwise: Some(Box::new(move |s, ui| read(s, ui, other, vec![]))),
        cancel: Some(Box::new(|_, _| {})),
    });
}
fn read(s: &mut Session, ui: &mut Ui, path: String, search: Vec<String>) {
    let name = pn_base::file_name(&path).to_string();
    let label = format!("{} · {name}", ui.cmds.label("timeline.import"));
    let mut a = json!({"op": "import", "path": path, "label": label});
    if !search.is_empty() {
        a["search"] = json!(search)
    }
    background_then(s, ui, &label, "import", "interchange", a, After::Read(name));
}
/// Metadata of Dolby Vision, for the timeline.
fn dolby(s: &mut Session, ui: &mut Ui, path: String) {
    let label = format!("{} · {}", ui.cmds.label("timeline.dolbyImport").trim_end_matches('…'), pn_base::file_name(&path));
    background_then(s, ui, &label, "import", "color_manage", json!({"op": "dolby", "path": path, "label": label}), After::Told);
}
fn interchange(s: &mut Session, ui: &mut Ui, path: String) {
    if natives::dolby(std::path::Path::new(&path)) {
        return dolby(s, ui, path);
    }
    if natives::draft(std::path::Path::new(&path)).is_some() {
        let label = format!("{} · {}", ui.cmds.label("timeline.import"), pn_base::file_name(&path));
        background_then(s, ui, &label, "import", "interchange", json!({"op": "import", "path": path, "dry_run": true}), After::Draft(path));
        return;
    }
    let subs = SUBTITLES.contains(&pn_base::file_ext(&path).to_ascii_lowercase().as_str());
    let id = if subs { "subtitle.import" } else { "timeline.import" };
    let label = format!("{} · {}", ui.cmds.label(id), pn_base::file_name(&path));
    let mut a = json!({"op": "import", "path": path, "label": label});
    if let (true, Some(q)) = (subs, s.seq()) {
        a["timeline"] = json!(format!("timeline:{}", q.id));
    }
    let path = a["path"].as_str().unwrap_or_default().to_string();
    if pn_base::file_ext(&path).eq_ignore_ascii_case("aaf") {
        // the sound that it holds lies beside it
        a["extract"] = json!(format!("{} Media", path.rsplit_once('.').map_or(&*path, |x| x.0)));
    }
    let name = pn_base::file_name(&path).to_string();
    background_then(s, ui, &label, "import", "interchange", a, After::Read(name));
}
/// Runs a command on a thread as a task with progress and Cancel (G-80).
pub fn background(s: &mut Session, ui: &mut Ui, label: &str, icon: &'static str, tool: &'static str, args: Value) -> Task {
    background_then(s, ui, label, icon, tool, args, After::Nothing)
}
pub fn background_then(s: &mut Session, ui: &mut Ui, label: &str, icon: &'static str, tool: &'static str, args: Value, after: After) -> Task {
    let (app, done, here) = (s.app.clone(), s.media.done.clone(), s.app.here());
    let who = app.activity.operated_by();
    s.tasks.spawn(label, icon, ui.waker(), move |t| {
        let progress = |p: f64, note: &str| t.progress(p as f32, note);
        let cancelled = || t.cancelled();
        let r = app.activity.for_driver(who, || app.for_project(&here, || app.call(&Ctx { progress: &progress, cancelled: &cancelled, actor: "person" }, tool, args)));
        let out = r.as_ref().map(|o| o.json.clone()).map_err(|e| format!("{e:#}"));
        if !t.cancelled() {
            done.lock().push(Done { after, out, here });
        }
        r.map(drop).or_else(|e| if crate::permit::is_own(&format!("{e:#}")) { Ok(()) } else { Err(e) })
    })
}
fn finished(s: &mut Session, ui: &mut Ui) {
    if s.media.importing.as_ref().is_some_and(|t| t.state() != TaskState::Running) {
        s.media.importing = None;
    }
    let v: Vec<Done> = std::mem::take(&mut *s.media.done.lock());
    if v.is_empty() {
        return;
    }
    s.renew();
    for d in v {
        if let After::Ejected(v) = &d.after {
            super::eject::done(s, ui, v, d.out.as_ref().map_err(String::as_str));
            continue;
        }
        let out = match d.out {
            Ok(o) => o,
            // (their own answer to a question)
            Err(e) if crate::permit::is_own(&e) => continue,
            Err(e) => {
                s.toast(ui, Toast::new(ToastKind::Error, crate::said::why(&e)));
                continue;
            }
        };
        // what it did, it did there: ids mean something else here
        if !d.here.is(&s.app.engine.doc) && !matches!(d.after, After::LutsRemoved(_) | After::Verified) {
            continue;
        }
        match d.after {
            After::Imported(before) | After::Picked(before, _) => imported(s, ui, &out, &before),
            After::Bins(name) => {
                let (made, here) = (json!({"bins": out["bins"]}), d.here.clone());
                s.when_free(ui, move |s, ui| if here.is(&s.app.engine.doc) { take_made(s, ui, &made) });
                differs(s, ui, &name, &out, Against::File);
            }
            After::Verified => verified(s, ui, &out),
            After::Scenes => {
                let n = out["results"].as_array().and_then(|r| r.last()).map_or(&out, |x| x)["cuts"].as_u64().or(out["cuts"].as_u64()).unwrap_or(0);
                s.toast(ui, Toast::new(ToastKind::Ok, trf("browser.n_scenes", &[("n", &(n + 1).to_string())])));
            }
            After::Timecode => timecode_read(s, ui, &out),
            After::Proxies => s.media.poll = Some((Instant::now(), true, false, d.here)),
            After::Transcodes => s.media.poll = Some((Instant::now(), false, true, d.here)),
            After::Relinked(id) => {
                let w: Vec<&str> = out["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                if !w.is_empty() {
                    let name = s.name(&Obj::Media(id));
                    s.toast(ui, Toast::new(ToastKind::Warn, trf("browser.linked_other", &[("name", &name), ("what", &w.join(", "))])));
                }
            }
            After::Corrected => {
                let n = |k: &str| out[k].as_u64().unwrap_or(0).to_string();
                s.toast(ui, Toast::new(ToastKind::Ok, trf("transcript.corrected", &[("n", &n("changed")), ("all", &n("words"))])));
            }
            After::Read(name) => _ = differs(s, ui, &name, &out, Against::File),
            After::Draft(path) => draft(s, ui, path, &out),
            After::Written(name, what) => {
                if !differs(s, ui, &name, &out, what) && what == Against::Grade {
                    s.toast(ui, Toast::new(ToastKind::Ok, trf("grade.saved_to", &[("path", &name)])));
                }
            }
            After::LutsRemoved(keys) => {
                super::taken::push(s, keys);
                let undo = ui.cmds.get("library.undo").map_or("", |d| d.name());
                for x in out["hidden"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    let name = crate::browser::colour::lut_name(x.trim_start_matches("lut:"));
                    s.toast(ui, Toast::new(ToastKind::Ok, trf("browser.lut_removed", &[("name", &name)])).action(undo, "library.undo"));
                }
                for x in out["removed"].as_array().into_iter().flatten() {
                    let name = pn_base::file_stem(x["path"].as_str().unwrap_or("")).to_string();
                    let n = x["used_by_clips"].as_u64().unwrap_or(0) + x["used_by_media_and_rules"].as_u64().unwrap_or(0);
                    let t = match n {
                        0 => Toast::new(ToastKind::Ok, trf("browser.lut_removed", &[("name", &name)])),
                        n => Toast::new(ToastKind::Warn, trf("browser.lut_used", &[("name", &name), ("n", &n.to_string())])),
                    };
                    s.toast(ui, t.action(undo, "library.undo"));
                }
            }
            After::Told => told(s, ui, &out),
            After::Key => crate::audio::produce::key_found(s, ui, &out),
            After::Heard => unheard(s, ui, &out),
            After::Nothing | After::Ejected(_) => {}
        }
        s.app.engine.looks.refresh(&s.f.p);
    }
}
/// What a command assumed or left out, a message for each.
pub fn told(s: &mut Session, ui: &mut Ui, out: &Value) {
    let of = |v: &Value| v["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>();
    for w in of(out).into_iter().chain(of(&out["originals"])).take(5) {
        s.toast(ui, Toast::new(ToastKind::Warn, crate::said::why(&w)))
    }
}
/// What `media_analyze op=ltc` read, item by item.
fn timecode_read(s: &mut Session, ui: &mut Ui, out: &Value) {
    for r in out["results"].as_array().into_iter().flatten() {
        let (name, n) = (r["name"].as_str().unwrap_or(""), r["channel"].to_string());
        let Some(tc) = r["start_timecode"].as_str().filter(|_| r["applied"] == true) else {
            let why = r["not_applied"].as_str().unwrap_or("");
            s.toast(ui, Toast::new(ToastKind::Warn, trf("media.ltc_not_kept", &[("name", name), ("n", &n), ("why", why)])));
            continue;
        };
        let gaps = r["dropouts"].as_array().map_or(0, Vec::len) + r["jumps"].as_array().map_or(0, Vec::len);
        let text = trf("media.ltc_kept", &[("name", name), ("n", &n), ("tc", tc)]);
        s.toast(ui, match gaps {
            0 => Toast::new(ToastKind::Ok, text),
            g => Toast::new(ToastKind::Warn, format!("{text} · {}", trf("media.ltc_gaps", &[("n", &g.to_string())]))),
        });
    }
}
/// Sound that nothing here decodes, and pictures that are not quite what was recorded, are said where they come in.
fn unheard(s: &mut Session, ui: &mut Ui, out: &Value) {
    for (key, of) in [("no_sound_decoder", "the sound of "), ("not_exact", "")] {
        for x in out[key].as_array().into_iter().flatten().take(3) {
            let text = format!("{of}{} is {}", x["name"].as_str().unwrap_or(""), x["why"].as_str().unwrap_or(""));
            s.toast(ui, Toast::new(ToastKind::Warn, crate::said::why(&text)));
        }
    }
}
/// Says later, from another thread, what is to be said of an import of the project `here`.
pub fn say_unheard(s: &Session, here: Here) -> impl Fn(&Value) + Send + 'static {
    let done = s.media.done.clone();
    move |out| {
        if !out["no_sound_decoder"].is_null() || !out["not_exact"].is_null() {
            done.lock().push(Done { after: After::Heard, out: Ok(out.clone()), here: here.clone() })
        }
    }
}
fn imported(s: &mut Session, ui: &mut Ui, out: &Value, before: &[Obj]) {
    let id = |v: &Value| v.as_str().and_then(|t| t.strip_prefix("media:")).and_then(|t| t.parse::<Id>().ok());
    let list = out.get("media").and_then(|m| m.get("imported")).or(out.get("imported"));
    let mut ids: Vec<Id> = list.and_then(Value::as_array).into_iter().flatten().filter_map(|m| id(&m["id"])).collect();
    if ids.is_empty() {
        ids = out["existing"].as_array().into_iter().flatten().filter_map(id).collect();
    }
    let failed: Vec<&Value> = out["failed"].as_array().into_iter().flatten().collect();
    // a copy says what it proved, and only that
    if let Some(n) = out["copied"].as_u64().map(|n| n + out["already_there"].as_u64().unwrap_or(0)).filter(|_| failed.is_empty()) {
        let n = n.to_string();
        let t = if out["proven"] == true {
            Toast::new(ToastKind::Ok, trf("browser.copied_proven", &[("n", &n)]))
        } else {
            // of several places, which one it is
            let place = out["places"].as_array().into_iter().flatten().find(|p| p["proven"] != true);
            let why = place
                .and_then(|p| Some(format!("{}: {}", pn_base::file_name(p["folder"].as_str()?), p["error"].as_str().or(p["failed"][0]["error"].as_str()).map(String::from).or(p["note"].as_str().map(crate::said::why))?)))
                .unwrap_or_else(|| out["note"].as_str().map_or(tr("browser.not_verified").text.into(), crate::said::why));
            Toast::new(ToastKind::Warn, trf("browser.copied_unproven", &[("n", &n), ("why", &why)]))
        };
        s.toast(ui, t);
        for w in out["one_disk"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            s.toast(ui, Toast::new(ToastKind::Warn, crate::said::why(w)))
        }
    }
    if let Some(f) = failed.first() {
        let name = pn_base::file_name(f["path"].as_str().unwrap_or("")).to_string();
        let more = if failed.len() > 1 { format!(" (+{})", failed.len() - 1) } else { String::new() };
        s.toast(ui, Toast::new(ToastKind::Error, format!("{name}{more}: {}", crate::said::why(f["error"].as_str().unwrap_or("")))));
    }
    unheard(s, ui, out);
    // what is taken for a clip is one, and what only may be one is asked about
    for l in out["lapses"].as_array().into_iter().flatten().filter(|l| l["one_clip"] == true) {
        let (n, name) = (l["count"].as_u64().unwrap_or(0).to_string(), pn_base::file_name(l["first"].as_str().unwrap_or("")).to_string());
        s.toast(ui, Toast::new(ToastKind::Info, trf("browser.lapse", &[("name", &name), ("n", &n)])));
    }
    let alike: Vec<String> = out["alike"].as_array().into_iter().flatten().filter_map(|a| Some(std::path::Path::new(a["folder"].as_str()?).join(a["first"].as_str()?).to_string_lossy().into_owned())).collect();
    if let Some(a) = out["alike"].as_array().and_then(|a| a.first()) {
        let (n, name) = (a["count"].as_u64().unwrap_or(0).to_string(), pn_base::file_name(a["first"].as_str().unwrap_or("")).to_string());
        s.toast(ui, Toast::new(ToastKind::Info, trf("browser.alike", &[("name", &name), ("n", &n)])).action(tr("browser.as_one").text, "media.asOneClip"));
    }
    s.media.alike = (!alike.is_empty()).then(|| (alike, s.media.bin, s.app.here()));
    // the selection follows unless something else was selected meanwhile
    if !ids.is_empty() {
        let (before, here) = (before.to_vec(), s.app.here());
        s.when_free(ui, move |s, ui| {
            if s.sel.to_vec() != before || !here.is(&s.app.engine.doc) {
                return;
            }
            s.sel.set(ids.iter().map(|i| Obj::Media(*i)));
            s.sel.lead = ids.first().map(|i| Obj::Media(*i));
            s.sel.anchor = s.sel.lead.clone();
            s.hold();
            ui.post(Reveal(Obj::Media(ids[0])));
        })
    }
}
/// What is in a file otherwise than it is here, or the other way round. False: nothing is.
pub fn differs(s: &mut Session, ui: &mut Ui, name: &str, out: &Value, side: Against) -> bool {
    let lines: Vec<&str> = out["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    match crate::notes::document(s, name, &lines, side) {
        Some(t) => {
            s.toast(ui, t);
            true
        }
        None => false,
    }
}
/// Rendered proxies and transcodes are attached or imported when they are done.
fn poll(s: &mut Session, ui: &mut Ui) {
    let Some((at, proxies, files, here)) = s.media.poll.clone() else { return };
    if !here.is(&s.app.engine.doc) {
        // they were made for a project that is not open any more: nothing is attached here
        s.media.poll = None;
        return;
    }
    if at.elapsed() < Duration::from_secs(2) {
        return ui.repaint_after(2.0);
    }
    let busy = s.app.engine.exporter.list().iter().any(|j| j.live());
    if proxies {
        let _ = s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "media_proxy", json!({"op": "status"}));
    }
    if files {
        background(s, ui, tr("browser.adding").text, "transcode", "media_transcode", json!({"op": "status"}));
    }
    s.media.poll = busy.then(|| (Instant::now(), proxies, files, here));
}
fn asks(s: &mut Session, ui: &mut Ui) {
    if let Some(p) = s.media.photos.as_ref().and_then(|t| t.0.poll()) {
        let here = s.media.photos.take().map(|t| t.1);
        if here.is_some_and(|h| s.meant(ui, &h)) {
            picked(s, ui, p)
        }
    }
    let mut k = 0;
    while k < s.media.asks.len() {
        let Some(v) = s.media.asks[k].1.poll() else {
            k += 1;
            continue;
        };
        let (ask, _, here) = s.media.asks.remove(k);
        let v: Vec<String> = v.into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let Some(first) = v.first().cloned() else { continue };
        // the items and the bin are of the project that was open when the panel was
        if !matches!(ask, Ask::Lut | Ask::Template | Ask::Favourite | Ask::CopyTo) && !s.meant(ui, &here) {
            continue;
        }
        match ask {
            Ask::Import(bin, run) => import_as(s, ui, v, bin, run.load(std::sync::atomic::Ordering::Relaxed)),
            Ask::Relink(ids) => {
                let ids: Vec<String> = ids.iter().map(|i| format!("media:{i}")).collect();
                let label = format!("{} · {}", ui.cmds.label("media.relink"), pn_base::file_name(&first));
                let mut a = json!({"op": "auto", "folders": v, "label": label});
                if !ids.is_empty() {
                    a["ids"] = json!(ids);
                }
                s.media.chosen = Some(v.iter().map(PathBuf::from).collect());
                background(s, ui, &label, "relink", "media_relink", a);
            }
            Ask::RelinkOne(id) => {
                let label = format!("{} · {}", ui.cmds.label("media.relink"), s.name(&Obj::Media(id)));
                background_then(s, ui, &label, "relink", "media_relink", json!({"op": "set", "id": format!("media:{id}"), "path": first, "label": label}), After::Relinked(id));
            }
            Ask::Proxy(id) => {
                let label = format!("{} · {}", ui.cmds.label("media.proxyAttach"), s.name(&Obj::Media(id)));
                background(s, ui, &label, "proxy", "media_proxy", json!({"op": "attach", "ids": [format!("media:{id}")], "path": first, "label": label}));
            }
            Ask::Lut => {
                let label = format!("{} · {}", ui.cmds.label("lut.import"), v.len());
                background(s, ui, &label, "lut", "lut", json!({"op": "import", "paths": v}));
            }
            Ask::Interchange | Ask::Subtitles => interchange(s, ui, first),
            Ask::Dolby => dolby(s, ui, first),
            Ask::Script => {
                let label = format!("{} · {}", ui.cmds.label("transcript.alignScript"), pn_base::file_name(&first));
                background(s, ui, &label, "subtitle", "transcript", json!({"op": "align_script", "script": first, "label": label}));
            }
            Ask::Originals(m) => {
                let label = format!("{} · {}", ui.cmds.label("multicam.linkOriginals"), pn_base::file_name(&first));
                background_then(s, ui, &label, "link", "multicam", json!({"op": "originals", "timeline": format!("timeline:{m}"), "paths": v, "label": label}), After::Told);
            }
            Ask::Switcher => {
                let label = format!("{} · {}", ui.cmds.label("media.importSwitcher"), pn_base::file_name(&first));
                background_then(s, ui, &label, "import", "interchange", json!({"op": "import", "kind": "switcher", "path": first, "label": label}), After::Told);
            }
            Ask::Moved(of) => crate::photo_moved::chosen(s, ui, of, &first),
            Ask::Follow => crate::photo_follow::chosen(s, ui, &first),
            Ask::Transcript(m) => {
                let label = format!("{} · {}", ui.cmds.label("transcript.load"), pn_base::file_name(&first));
                let a = json!({"op": "import", "id": format!("media:{m}"), "path": first, "corrected": true, "label": label});
                background_then(s, ui, &label, "import", "transcript", a, After::Corrected);
            }
            Ask::Bin(bin) => import_bin(s, ui, first, bin),
            Ask::Metadata => super::object::open_metadata(s, ui, &first),
            Ask::Watched(bin) => {
                let mut a = json!({"watch": first});
                if bin != 0 {
                    a["bin"] = json!(format!("bin:{bin}"));
                }
                if s.run(ui, "media_import", a).is_some() {
                    ui.set_hint(&trf("media.watched", &[("name", &pn_base::file_name(&first))]));
                }
            }
            Ask::Template => super::title::import(s, ui, &first),
            Ask::Favourite => add_favourite(ui, &first),
            Ask::Sounds => index_sounds(s, ui, vec![first.clone()]),
            Ask::CopyTo | Ask::Ingest | Ask::Photos(_) => {
                s.media.copy_to = first.clone().into();
                ui.persist.set("browser/copy_to", first);
                // (several folders: a copy in each)
                s.media.copy_also = v[1..].iter().map(PathBuf::from).collect();
                ui.persist.set("browser/copy_also", v[1..].join("\n"));
                match ask {
                    Ask::Ingest => ingest(s, ui),
                    Ask::Photos(p) => picked(s, ui, p),
                    _ => {}
                }
            }
        }
    }
    let mut k = 0;
    while k < s.media.saves.len() {
        let Some(v) = s.media.saves[k].2.poll() else {
            k += 1;
            continue;
        };
        let (id, bin, _, here) = s.media.saves.remove(k);
        let Some(p) = v else { continue };
        // the timeline and the bin are of the project that was open when the panel was
        if !s.meant(ui, &here) {
            continue;
        }
        let label = format!("{} · {}", ui.cmds.label(id), pn_base::file_name(&p.to_string_lossy()));
        if id == "template.export" {
            super::title::export(s, ui, bin, &p.to_string_lossy());
            continue;
        }
        if id == "timeline.turnover" {
            let mut p = p;
            // (a name without its ending is meant as one)
            if pn_base::file_ext(&p.to_string_lossy()) != "aaf" {
                p = PathBuf::from(format!("{}.aaf", p.to_string_lossy()))
            }
            background(s, ui, &label, "save", "interchange", json!({"op": "export", "format": "daw", "path": p, "reference": "queue", "overwrite": true}));
            continue;
        }
        if id == "timeline.dolbySave" {
            background(s, ui, &label, "save", "color_manage", json!({"op": "dolby", "to": p, "overwrite": true}));
            continue;
        }
        if id == "timeline.shotFolder" {
            // (the panel asked whether what has the name may be replaced)
            background(s, ui, &label, "save", "interchange", json!({"op": "export", "format": "vfx", "path": p, "overwrite": true}));
            continue;
        }
        if id == "media.exportList" {
            let ids: Vec<String> = s.ids(Kind::Media).iter().map(|i| format!("media:{i}")).collect();
            let mut a = json!({"op": "export", "path": p, "overwrite": true});
            if !ids.is_empty() {
                a["ids"] = json!(ids);
            }
            background(s, ui, &label, "save", "media_table", a);
            continue;
        }
        if id == "transcript.save" {
            let mut a = json!({"op": "export", "path": p, "overwrite": true});
            if bin != 0 {
                a["id"] = json!(format!("media:{bin}"));
            }
            background(s, ui, &label, "save", "transcript", a);
            continue;
        }
        if bin != 0 {
            background(s, ui, &label, "save", "bin_file", json!({"op": "export", "bin": format!("bin:{bin}"), "path": p, "overwrite": true}));
            continue;
        }
        let name = pn_base::file_name(&p.to_string_lossy()).to_string();
        background_then(s, ui, &label, "save", "interchange", json!({"op": "export", "path": p, "overwrite": true}), After::Written(name, Against::Timeline));
    }
}
// ---------------------------------------------------------------- favourites of places
pub fn favourites(ui: &Ui) -> Vec<String> {
    ui.persist.get("browser/places").map(|t| t.split('\n').filter(|x| !x.is_empty()).map(str::to_string).collect()).unwrap_or_default()
}
pub fn add_favourite(ui: &mut Ui, path: &str) {
    let mut v = favourites(ui);
    if !v.iter().any(|x| x == path) {
        v.push(path.into());
        ui.persist.set("browser/places", v.join("\n"));
        ui.relayout();
    } else {
        ui.held_back("it is a favourite already");
    }
}
pub fn remove_favourite(ui: &mut Ui, path: &str) {
    let mut v = favourites(ui);
    v.retain(|x| x != path);
    ui.persist.set("browser/places", v.join("\n"));
    ui.relayout();
}
/// Folders that media came from, the newest first.
pub const RECENT_PLACES: &str = "browser/recent_places";
pub fn been(ui: &mut Ui, dir: &std::path::Path) {
    let d = dir.to_string_lossy().into_owned();
    if d.is_empty() {
        return;
    }
    let mut v: Vec<String> = ui.persist.get(RECENT_PLACES).map(|t| t.split('\n').filter(|x| !x.is_empty()).map(str::to_string).collect()).unwrap_or_default();
    v.retain(|x| *x != d);
    v.insert(0, d);
    v.truncate(8);
    ui.persist.set(RECENT_PLACES, v.join("\n"));
}
/// `transcript.save`: of a recording, or (0) of the timeline.
pub fn save_transcript(s: &mut Session, ui: &mut Ui, media: Id) {
    let of = if media != 0 { s.name(&Obj::Media(media)) } else { s.seq().map(|q| q.name.clone()).unwrap_or_default() };
    let name = format!("{}.txt", pn_base::file_stem(&of));
    let t = ui.plat.save_panel(SavePanel { title: ui.cmds.label("transcript.save"), name, extensions: ["txt", "csv", "srt"].map(String::from).to_vec(), ..Default::default() });
    s.media.saves.push(("transcript.save", media, t, s.app.here()));
}
/// `transcript.alignScript`: a Fountain, Final Draft or text file.
pub fn ask_script(s: &mut Session, ui: &mut Ui) {
    let mut o = OpenPanel::file().types(&["fountain", "fdx", "txt", "spmd"]).title(ui.cmds.label("transcript.alignScript"));
    o.multiple = false;
    let t = ui.plat.open_panel(o);
    s.media.asks.push((Ask::Script, t, s.app.here()));
}
/// `media.importSwitcher`: the folder of a switcher's recording.
pub fn ask_switcher(s: &mut Session, ui: &mut Ui) {
    let mut o = OpenPanel::folder().title(ui.cmds.label("media.importSwitcher"));
    o.multiple = false;
    let t = ui.plat.open_panel(o);
    s.media.asks.push((Ask::Switcher, t, s.app.here()));
}
/// `photo.fromLightroom`: a catalogue, a preset or a folder of presets; `photo.lightroomFolder`: the folder of the photos of a catalogue.
pub fn ask_moved(s: &mut Session, ui: &mut Ui, of: Option<PathBuf>) {
    let mut o = match of {
        Some(_) => OpenPanel::folder().title(ui.cmds.label("photo.lightroomFolder")),
        None => OpenPanel::file().types(&["lrcat", "xmp"]).title(ui.cmds.label("photo.fromLightroom")),
    };
    o.multiple = false;
    let t = ui.plat.open_panel(o);
    s.media.asks.push((Ask::Moved(of), t, s.app.here()));
}
/// `photo.follow`: a folder.
pub fn ask_follow(s: &mut Session, ui: &mut Ui) {
    let mut o = OpenPanel::folder().title(ui.cmds.label("photo.follow"));
    o.multiple = false;
    let t = ui.plat.open_panel(o);
    s.media.asks.push((Ask::Follow, t, s.app.here()));
}
/// `multicam.linkOriginals`: folders (or files) of what the cameras recorded on their own cards.
pub fn ask_originals(s: &mut Session, ui: &mut Ui, multicam: Id) {
    let mut o = OpenPanel::folder().title(ui.cmds.label("multicam.linkOriginals"));
    o.multiple = true;
    let t = ui.plat.open_panel(o);
    s.media.asks.push((Ask::Originals(multicam), t, s.app.here()));
}
/// `transcript.load`: a document of what is said in a recording, corrected.
pub fn load_transcript(s: &mut Session, ui: &mut Ui, media: Id) {
    let mut o = OpenPanel::file().types(&["txt", "csv", "srt", "vtt"]).title(ui.cmds.label("transcript.load"));
    o.multiple = false;
    let t = ui.plat.open_panel(o);
    s.media.asks.push((Ask::Transcript(media), t, s.app.here()));
}
/// The bins that are chosen, else the open one.
fn bins_meant(s: &Session) -> Vec<Id> {
    let mut v = s.ids(Kind::Bin);
    if v.is_empty() {
        v.extend(own_bin(s));
    }
    v.retain(|b| s.f.p.bins.iter().any(|x| x.id == *b));
    v
}
pub fn ask_favourite(s: &mut Session, ui: &mut Ui) {
    let t = ui.plat.open_panel(OpenPanel::folder());
    s.media.asks.push((Ask::Favourite, t, s.app.here()));
}
/// A folder for the sound library.
pub fn ask_sounds(s: &mut Session, ui: &mut Ui) {
    let t = ui.plat.open_panel(OpenPanel::folder());
    s.media.asks.push((Ask::Sounds, t, s.app.here()));
}
/// Looks through a folder of sounds in the background; none = all of them again.
pub fn index_sounds(s: &mut Session, ui: &mut Ui, paths: Vec<String>) {
    let label = tr("sounds.add").text.to_string();
    let mut a = json!({"op": "index"});
    if !paths.is_empty() {
        a["paths"] = json!(paths)
    }
    // (a folder whose disk is away is said)
    background_then(s, ui, &label, "media", "sound_library", a, After::Told);
}
pub fn ask_copy_to(s: &mut Session, ui: &mut Ui) {
    let t = ui.plat.open_panel(OpenPanel { multiple: true, ..OpenPanel::folder() });
    s.media.asks.push((Ask::CopyTo, t, s.app.here()));
}
/// `media.photos`: the person picks of the photo library of the system, which nobody else sees.
pub fn ask_photos(s: &mut Session, ui: &mut Ui) {
    if s.driven {
        return ui.held_back(tr("photos.person").text);
    }
    if s.media.photos.is_none() {
        s.media.photos = Some((ui.plat.pick_photos(), s.app.here()))
    }
}
/// What was picked is copied and checked like the files of a card.
fn picked(s: &mut Session, ui: &mut Ui, mut p: pn_ui::core::Picked) {
    if !p.failed.is_empty() {
        let (n, why) = (p.failed.len().to_string(), p.failed.iter().take(3).cloned().collect::<Vec<_>>().join("\n"));
        s.toast(ui, Toast::new(ToastKind::Error, format!("{}\n{why}", trf("photos.failed", &[("n", &n)]))));
        p.failed.clear()
    }
    if !p.files.is_empty() {
        let v = p.files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
        copy(s, ui, v, "media.photos", Some(p))
    }
}
/// Copies the selected files with checksums and imports the copies.
pub fn ingest(s: &mut Session, ui: &mut Ui) {
    let v = files(s);
    if v.is_empty() {
        return ui.set_hint(tr("reason.no_files").text);
    }
    copy(s, ui, v, "media.ingest", None)
}
fn copy(s: &mut Session, ui: &mut Ui, v: Vec<String>, cmd: &'static str, photos: Option<pn_ui::core::Picked>) {
    if s.media.copy_to.as_os_str().is_empty() && crate::ingest_presets::chosen(ui).is_none_or(|p| p.values.get("to").is_none()) {
        let t = ui.plat.open_panel(OpenPanel { multiple: true, ..OpenPanel::folder() });
        s.media.asks.push((photos.map_or(Ask::Ingest, Ask::Photos), t, s.app.here()));
        return;
    }
    let to = s.media.copy_to.to_string_lossy().into_owned();
    let label = format!("{} · {}", ui.cmds.label(cmd), trf("browser.n_files", &[("n", &v.len().to_string())]));
    let before = s.sel.to_vec();
    let after = match photos {
        Some(p) => After::Picked(before, p),
        None => After::Imported(before),
    };
    if let Some(p) = crate::ingest_presets::chosen(ui) {
        return by_preset(s, ui, &label, json!({"paths": v}), &p.name, after);
    }
    let mut a = json!({"paths": v, "to": to, "verify": s.media.verify.id(), "label": label});
    if !s.media.copy_also.is_empty() {
        a["also"] = json!(s.media.copy_also);
    }
    if s.media.bin != 0 {
        a["bin"] = json!(format!("bin:{}", s.media.bin));
    }
    s.media.copying = Some(background_then(s, ui, &label, "memory_card", "media_ingest", a, after));
}
/// Copies by a preset; where it does not say where to, or into which bin, what the files view says counts.
fn by_preset(s: &mut Session, ui: &mut Ui, label: &str, mut a: Value, name: &str, after: After) {
    (a["op"], a["preset"], a["label"]) = (json!("ingest"), json!(name), json!(label));
    let p = crate::ingest_presets::chosen(ui);
    if p.as_ref().is_some_and(|p| p.values.get("to").is_none()) && !s.media.copy_to.as_os_str().is_empty() {
        a["to"] = json!(s.media.copy_to);
    }
    s.media.copying = Some(background_then(s, ui, label, "memory_card", "media_manage", a, after));
}
pub fn scenes_timeline(s: &mut Session, ui: &mut Ui, label: &str, ops: Value) {
    background_then(s, ui, label, "film", "batch", json!({"ops": ops, "label": label}), After::Scenes);
}
/// Folders and lists that `media.verifyCopies` holds against each other: what is chosen, else the folder that is shown.
fn listed(s: &Session) -> Option<String> {
    let one = |f: &str| pn_base::file_ext(f).eq_ignore_ascii_case("mhl") || std::path::Path::new(f).is_dir();
    match &files(s)[..] {
        [f] => Some(f.clone()).filter(|f| one(f)),
        [] => Some(s.media.folder.to_string_lossy().into_owned()).filter(|f| !f.is_empty()),
        _ => None,
    }
}
fn verified(s: &mut Session, ui: &mut Ui, out: &Value) {
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    let (all, bad) = (n(&out["files"]), n(&out["bad_count"]));
    let more: u64 = out["lists"].as_array().into_iter().flatten().map(|l| n(&l["not_listed_count"])).min().unwrap_or(0);
    let mut text = if bad == 0 {
        trf("verify.same", &[("n", &all.to_string())])
    } else {
        let names: Vec<&str> = out["bad"].as_array().into_iter().flatten().take(3).filter_map(|b| b["file"].as_str()).collect();
        trf("verify.bad", &[("n", &bad.to_string()), ("all", &all.to_string()), ("names", &names.join(", "))])
    };
    if more > 0 {
        text = format!("{text} · {}", trf("verify.more", &[("n", &more.to_string())]));
    }
    s.toast(ui, Toast::new(if bad == 0 && out["ok"] == true { ToastKind::Ok } else { ToastKind::Error }, text));
}
/// Bring an object into view in the pool; pages without a pool give way to the Edit page.
pub fn reveal(s: &mut Session, ui: &mut Ui, o: Obj) {
    if !matches!(s.page, Page::Media | Page::Edit | Page::Cut) {
        s.last_page = s.page;
        s.page = Page::Edit;
    }
    ui.post(Reveal(o));
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !acts(phase) {
        return false;
    }
    if id.starts_with("object.") {
        let v = s.subjects();
        return object_verb(s, ui, id, &v);
    }
    let ids = s.ids(Kind::Media);
    let addr: Vec<String> = ids.iter().map(|i| format!("media:{i}")).collect();
    let what = |s: &Session| match ids.len() {
        1 => s.name(&Obj::Media(ids[0])),
        n => trf("browser.n_items", &[("n", &n.to_string())]),
    };
    let label = format!("{} · {}", ui.cmds.label(id), what(s));
    match id {
        "media.import" | "media.importSequence" => {
            let v = files(s);
            let bin = s.media.bin;
            let run = id == "media.importSequence";
            s.media.alike = None;
            if v.is_empty() {
                let on = Arc::new(std::sync::atomic::AtomicBool::new(run));
                let choice = PanelChoice { label: tr("browser.as_sequence").text.into(), on: on.clone() };
                let o = OpenPanel { directories: true, choice: Some(choice), ..OpenPanel::files() };
                let t = ui.plat.open_panel(o);
                s.media.asks.push((Ask::Import(bin, on), t, s.app.here()));
            } else {
                import_as(s, ui, v, bin, run);
            }
        }
        "media.asOneClip" => {
            match s.media.alike.take().filter(|a| a.2.is(&s.app.engine.doc)) {
                Some((first, home, _)) => import_as(s, ui, first, home, true),
                None => ui.set_hint(tr("reason.no_numbered").text),
            }
        }
        "media.photos" => ask_photos(s, ui),
        "media.ingest" => ingest(s, ui),
        "media.ingestCard" => match crate::ingest_presets::chosen(ui) {
            Some(p) => {
                let after = After::Imported(s.sel.to_vec());
                by_preset(s, ui, &ui.cmds.label(id).to_string(), json!({}), &p.name, after)
            }
            None => ui.set_hint(tr("reason.no_ingest_preset").text),
        },
        "media.ingestPresets" | "ingest.back" => _ = crate::ingest_presets::run(s, ui, id),
        "media.showCard" => {
            if let Some(c) = crate::ingest_presets::cards(s).pop() {
                s.media.folder = PathBuf::from(c.0);
                if s.page != Page::Media {
                    s.last_page = s.page;
                    s.page = Page::Media;
                }
            }
        }
        "media.verifyCopies" => match listed(s) {
            Some(f) => _ = background_then(s, ui, &format!("{} · {}", ui.cmds.label(id), pn_base::file_name(&f)), "check", "media_manage", json!({"op": "verify", "path": f}), After::Verified),
            None => ui.set_hint(tr("reason.no_list").text),
        },
        "bin.new" => {
            let parent = s.media.bin;
            let mut a = json!({"op": "bin_create", "name": tr("browser.new_bin").text, "label": ui.cmds.label(id)});
            if parent != 0 {
                a["parent"] = json!(format!("bin:{parent}"));
            }
            if let Some(b) = s.run(ui, "media_set", a).and_then(|o| o.json["bin"].as_u64()) {
                name_it(s, ui, Obj::Bin(b));
            }
        }
        "media.relink" => {
            let (one, ask) = match ids[..] {
                [m] => (true, Ask::RelinkOne(m)),
                _ => (false, Ask::Relink(ids.clone())),
            };
            let p = if one { OpenPanel::file() } else { OpenPanel::folder() };
            let t = ui.plat.open_panel(p.title(label));
            s.media.asks.push((ask, t, s.app.here()));
        }
        "media.proxies" => {
            let v: Vec<String> = ids.iter().filter(|i| s.f.p.media.get(i).is_some_and(|m| needs_proxy(m))).map(|i| format!("media:{i}")).collect();
            if !ids.is_empty() && v.is_empty() {
                ui.set_hint(tr("reason.no_proxy_needed").text);
                return true;
            }
            let mut a = json!({"op": "generate"});
            if !v.is_empty() {
                a["ids"] = json!(v);
            }
            background_then(s, ui, &label, "proxy", "media_proxy", a, After::Proxies);
        }
        "media.proxyAttach" => {
            if let [m] = ids[..] {
                let t = ui.plat.open_panel(OpenPanel::file().title(label));
                s.media.asks.push((Ask::Proxy(m), t, s.app.here()));
            }
        }
        "media.proxyRemove" => {
            s.run(ui, "media_proxy", json!({"op": "remove", "ids": addr, "label": label}));
        }
        "media.transcode" => {
            background_then(s, ui, &label, "transcode", "media_transcode", json!({"op": "start", "ids": addr}), After::Transcodes);
        }
        "media.renewSound" => {
            let v: Vec<String> = ids.iter().filter(|i| sounds(s, **i)).map(|i| format!("media:{i}")).collect();
            background(s, ui, &label, "waveform", "audio_process", json!({"op": "renew", "ids": v}));
        }
        "media.openObjects" => {
            if let [m] = ids[..] {
                let label = format!("{label} · {}", s.name(&Obj::Media(m)));
                background_then(s, ui, &label, "waveform", "audio_bus", json!({"op": "objects", "media": format!("media:{m}"), "label": label}), After::Told);
            }
        }
        "media.ltc" => {
            let v: Vec<String> = ids.iter().filter(|i| sounds(s, **i)).map(|i| format!("media:{i}")).collect();
            background_then(s, ui, &label, "waveform", "media_analyze", json!({"op": "ltc", "ids": v, "write": true, "label": label}), After::Timecode);
        }
        "media.takes" => {
            crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
            ui.persist.set_bool("section/media/takes", true);
            crate::best_takes::look(s, ui, ids.clone())
        }
        "media.scenes" => {
            let Some(m) = ids.iter().copied().find(|i| s.f.p.media.get(i).is_some_and(|m| m.info.has_video() && !m.info.is_still())) else {
                ui.set_hint(tr("reason.no_source").text);
                return true;
            };
            s.click(Obj::Media(m), None);
            crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
            ui.persist.set_bool("section/media/scenes", true);
            crate::scenes::look(s, ui, m, 0.5)
        }
        "media.sceneSubclips" | "media.sceneTimeline" => return crate::scenes::run(s, ui, id),
        "media.conform" => {
            let v = conformable(s);
            let rate = conform_rate(s);
            // all of them already: back to how they were recorded
            let back = v.iter().all(|x| x.played);
            let items: Vec<String> = v.iter().filter(|x| !x.clip).map(|x| x.addr.clone()).collect();
            let mut calls = vec![];
            if !items.is_empty() {
                let r = if back { String::new() } else { rate.to_string() };
                calls.push(("media_set", json!({"op": "set", "ids": items, "values": {"attributes": {"conform_rate": r}}})));
            }
            for x in v.iter().filter(|x| x.clip) {
                calls.push(("speed", json!({"op": "set", "clips": [x.addr], "ripple": true, "preserve_pitch": back, "speed": if back { 1.0 } else { x.pace }})));
            }
            super::cut::all(s, ui, label, calls);
        }
        "media.subclip" => {
            let calls: Vec<(&'static str, Value)> = if ids.is_empty() {
                let range = s.seq().and_then(|q| Some((q.clone(), q.mark_in?, q.mark_out?)));
                let one = |c: ClipRef| {
                    let mut a = json!({"op": "create", "clip": format!("clip:{}", c.id)});
                    // in and out, where they lie on it
                    if let Some((q, x, y)) = range.as_ref().filter(|r| r.1 < c.end() && r.2 > c.start) {
                        (a["from"], a["to"]) = (json!(format!("{}f", q.rate.to_frame(*x.max(&c.start)))), json!(format!("{}f", q.rate.to_frame(*y.min(&c.end())))));
                    }
                    ("media_subclip", a)
                };
                subclip_clips(s).into_iter().map(one).collect()
            } else {
                let marked = ids.iter().filter(|i| s.f.p.media.get(i).is_some_and(|m| m.mark_in.is_some() || m.mark_out.is_some()));
                marked.map(|i| ("media_subclip", json!({"op": "create", "id": format!("media:{i}")}))).collect()
            };
            let n = calls.len();
            if super::cut::all(s, ui, label.clone(), calls).is_some() {
                s.toast(ui, Toast::new(ToastKind::Info, format!("{label} · {}", trf("media.subclips", &[("n", &n.to_string())]))));
            }
        }
        "media.subclipLift" => {
            let a: Vec<String> = ids.iter().filter(|i| s.f.p.media.get(i).is_some_and(|m| m.limit.is_some())).map(|i| format!("media:{i}")).collect();
            s.run(ui, "media_subclip", json!({"op": "lift", "ids": a, "label": label}));
        }
        "media.rate" => {
            let cur = ids.iter().filter_map(|i| s.f.p.media.get(i)).map(|m| m.rating).max().unwrap_or(0);
            rate(s, ui, if cur >= 5 { 0 } else { cur as i32 + 1 });
        }
        "timeline.fromMedia" => {
            let name = what(s);
            s.run(ui, "timeline", json!({"op": "from_media", "media": addr, "name": name, "label": label}));
        }
        "timeline.import" | "subtitle.import" => {
            let subs = id == "subtitle.import";
            // (a draft is a folder, or the document in it; projects of other programs are answered with what to export there)
            let others = || natives::NATIVES.iter().flat_map(|n| n.exts).copied();
            let types: Vec<&str> = if subs { SUBTITLES.to_vec() } else { TIMELINES.iter().copied().chain(["json"]).chain(others()).collect() };
            let o = OpenPanel { directories: !subs, ..OpenPanel::file().types(&types) };
            let t = ui.plat.open_panel(o);
            s.media.asks.push((if subs { Ask::Subtitles } else { Ask::Interchange }, t, s.app.here()));
        }
        "subtitle.ofFile" => {
            let Some((m, clip)) = with_words(s) else { return true };
            let mut a = json!({"op": "subtitles", "id": format!("media:{m}")});
            let placed = s.seq().is_some_and(|q| q.video.iter().chain(&q.audio).any(|t| t.clips.iter().any(|c| c.media == m)));
            match clip {
                Some(c) => a["clip"] = json!(format!("clip:{c}")),
                // (what is not on the timeline begins at the playhead)
                None if !placed => a["offset"] = json!(s.f.t.secs()),
                None => {}
            }
            let label = format!("{} · {}", ui.cmds.label(id), s.f.p.media.get(&m).map(|m| m.name.clone()).unwrap_or_default());
            background(s, ui, &label, "subtitle", "media_text", a);
        }
        "timeline.save" | "subtitle.save" => {
            let subs = id == "subtitle.save";
            let ext: Vec<String> = if subs { SUBTITLES.iter() } else { TIMELINES.iter() }.map(|x| x.to_string()).collect();
            let name = format!("{}.{}", s.seq().map(|q| q.name.clone()).unwrap_or_default(), if subs { "srt" } else { "fcpxml" });
            let t = ui.plat.save_panel(SavePanel { title: ui.cmds.label(id), name, extensions: ext, ..Default::default() });
            s.media.saves.push((if subs { "subtitle.save" } else { "timeline.save" }, 0, t, s.app.here()));
        }
        "timeline.shotFolder" => {
            let name = format!("{} VFX", s.seq().map(|q| q.name.clone()).unwrap_or_default());
            let t = ui.plat.save_panel(SavePanel { title: ui.cmds.label(id), name, ..Default::default() });
            s.media.saves.push(("timeline.shotFolder", 0, t, s.app.here()));
        }
        "timeline.dolbyImport" => {
            let t = ui.plat.open_panel(OpenPanel::file().types(&["xml"]));
            s.media.asks.push((Ask::Dolby, t, s.app.here()));
        }
        "timeline.dolbySave" => {
            let name = s.seq().and_then(|q| q.dolby.as_ref().map(|d| d.name.clone())).unwrap_or_default();
            let t = ui.plat.save_panel(SavePanel { title: ui.cmds.label(id), name, extensions: vec!["xml".into()], ..Default::default() });
            s.media.saves.push(("timeline.dolbySave", 0, t, s.app.here()));
        }
        "timeline.turnover" => {
            let name = format!("{}.aaf", s.seq().map(|q| q.name.clone()).unwrap_or_default());
            let t = ui.plat.save_panel(SavePanel { title: ui.cmds.label(id), name, extensions: vec!["aaf".into()], ..Default::default() });
            s.media.saves.push(("timeline.turnover", 0, t, s.app.here()));
        }
        "bin.window" => {
            for b in bins_meant(s) {
                if !s.win.bins.contains(&b) {
                    s.win.bins.push(b);
                }
            }
            ui.relayout();
        }
        "media.watch" => {
            let on: Vec<_> = s.app.engine.watched.folders().into_iter().filter(|f| !f.photos).collect();
            if on.is_empty() {
                let t = ui.plat.open_panel(OpenPanel::folder());
                let bin = s.media.bin;
                s.media.asks.push((Ask::Watched(bin), t, s.app.here()));
            } else {
                for f in on {
                    s.run(ui, "media_import", json!({"watch": f.path, "stop": true}));
                }
            }
        }
        "media.importList" => {
            let t = ui.plat.open_panel(OpenPanel::file().types(&["csv", "tsv", "txt"]));
            s.media.asks.push((Ask::Metadata, t, s.app.here()));
        }
        "media.exportList" => {
            let t = ui.plat.save_panel(SavePanel { title: ui.cmds.label(id), name: format!("{}.csv", s.f.p.name), extensions: vec!["csv".into()], ..Default::default() });
            s.media.saves.push(("media.exportList", 0, t, s.app.here()));
        }
        "bin.import" => {
            let bin = s.media.bin;
            let t = ui.plat.open_panel(OpenPanel::file().types(&BINS));
            s.media.asks.push((Ask::Bin(bin), t, s.app.here()));
        }
        "bin.save" => {
            if let Some(b) = own_bin(s) {
                let name = format!("{}.pouncebin", s.name(&Obj::Bin(b)));
                let t = ui.plat.save_panel(SavePanel { title: ui.cmds.label(id), name, extensions: BINS.map(String::from).to_vec(), ..Default::default() });
                s.media.saves.push(("bin.save", b, t, s.app.here()));
            }
        }
        "lut.import" => {
            let mut o = OpenPanel::files().types(&LUTS);
            o.directories = true;
            let t = ui.plat.open_panel(o);
            s.media.asks.push((Ask::Lut, t, s.app.here()));
        }
        "media.eject" => super::eject::run(s, ui),
        "media.folder" => {
            // the files are on the Media page
            if s.page != Page::Media {
                s.last_page = s.page;
                s.page = Page::Media;
            }
            ui.post(crate::browser::files::EditPath);
        }
        "media.refresh" => {
            let f = s.media.folder.clone();
            s.app.engine.files.refresh(&f.to_string_lossy());
            s.app.engine.looks.refresh(&s.f.p);
            // (what is the same on the disk looks the same)
            let what = ui.cmds.label(id);
            s.say(ui, what);
        }
        "reel.name" | "reel.timecode" | "reel.camera" | "reel.duration" => {
            let order = pn_commands::reel::ORDERS.iter().copied().find(|o| id.strip_prefix("reel.") == Some(o)).unwrap_or("name");
            if let Some(b) = reel_bin(s) {
                if s.show_reel(b, order) {
                    // the source side is driven, and the bin is what it shows
                    s.sel.replace(Obj::Bin(b));
                    s.held = true;
                } else {
                    ui.set_hint(tr("reel.nothing").text);
                }
            }
        }
        "media.listen" => {
            let one = ids.iter().copied().find(|i| s.f.p.media.get(i).is_some_and(|m| m.info.has_audio()));
            if let Some(i) = one {
                let plays = s.source.media == i && s.source.file.is_none() && s.app.engine.source.is_playing();
                let at = s.f.p.media.get(&i).and_then(|m| m.mark_in).unwrap_or_default();
                listen(s, ui, i, (!plays).then_some(at));
            }
        }
        "media.show" => {
            for p in shown_paths(s).take(8).collect::<Vec<_>>() {
                ui.plat.reveal(std::path::Path::new(&p));
            }
        }
        _ => return false,
    }
    true
}
/// An item is heard: from there, or it stops. It is shown on the source side meanwhile; what is being edited stays as it is.
pub fn listen(s: &mut Session, ui: &mut Ui, id: Id, from: Option<pn_base::Time>) {
    let pb = s.app.engine.source.clone();
    let Some(t) = from else {
        pb.pause();
        return ui.repaint();
    };
    // the picture under the pointer gives way to what plays
    s.end_skim();
    s.show_source(id);
    pb.seek(t, false);
    if !pb.is_playing() {
        pb.play(1.0);
    }
    ui.repaint();
}
/// Select something new and let its name be typed.
pub fn name_it(s: &mut Session, ui: &mut Ui, o: Obj) {
    s.sel.replace(o.clone());
    s.hold();
    ui.post(Reveal(o));
    ui.cmds.enable("object.edit", Ok(()));
    ui.run("object.edit");
}
/// Rating of the selected media: 0 none, 1 to 5, -1 rejected.
pub fn rate(s: &mut Session, ui: &mut Ui, n: i32) {
    let v = addrs(s, &s.sel.to_vec(), Kind::Media);
    if v.is_empty() {
        return;
    }
    let label = format!("{} {}", ui.cmds.label("media.rate"), if n < 0 { tr("browser.rejected").text.to_string() } else { "★".repeat(n as usize) });
    s.run(ui, "media_set", json!({"op": "set", "ids": v, "values": {"rating": n}, "label": label}));
}
/// A number on chosen items of the pool: 1 to 5 stars, 6 to 9 a label colour; the same again takes it away. False: none is chosen.
pub fn number(s: &mut Session, ui: &mut Ui, n: usize) -> bool {
    let v: Vec<_> = s.ids(Kind::Media).iter().filter_map(|i| s.f.p.media.get(i).cloned()).collect();
    if v.is_empty() {
        return false;
    }
    match n {
        1..=5 => rate(s, ui, if v.iter().all(|m| m.rating == n as i8) { 0 } else { n as i32 }),
        _ => {
            let Some(c) = crate::photo_grid::COLOURS.get(n.wrapping_sub(6)) else { return false };
            label(s, ui, if v.iter().all(|m| crate::photo_grid::label_id(m.label) == *c) { "none" } else { c })
        }
    }
    true
}
/// Label colour of the selected media, bins or timelines.
pub fn label(s: &mut Session, ui: &mut Ui, id: &str) {
    let v = s.sel.to_vec();
    let label = ui.cmds.label("object.label");
    match v.first().map(Obj::kind) {
        Some(Kind::Media) => {
            let a = addrs(s, &v, Kind::Media);
            s.run(ui, "media_set", json!({"op": "set", "ids": a, "values": {"label": id}, "label": label}));
        }
        Some(Kind::Bin) => {
            let ops: Vec<Value> = v
                .iter()
                .filter(|o| !matches!(o, Obj::Bin(i) if *i == 0 || smart::is(*i)))
                .map(|o| json!({"tool": "media_set", "args": {"op": "bin_set", "bin": s.addr(o), "color": id}}))
                .collect();
            s.run(ui, "batch", json!({"ops": ops, "label": label}));
        }
        _ => {}
    }
}
fn addrs(s: &Session, v: &[Obj], k: Kind) -> Vec<String> {
    v.iter().filter(|o| o.kind() == k).map(|o| s.addr(o)).collect()
}
fn why(s: &mut Session, ui: &mut Ui) {
    if !ui.popup_open(WHY) {
        if s.media.why.take().is_some() {
            ui.remove_state::<Option<pn_ui::prelude::Rect>>(WHY);
        }
        return;
    }
    if let Some(p) = s.media.why.clone() {
        crate::browser::colour::why_popover(ui, s, WHY, &p);
    }
}
fn note(s: &mut Session, ui: &mut Ui) {
    if !ui.popup_open(NOTE) {
        s.media.note = None;
        return;
    }
    let Some((v, mut text)) = s.media.note.take() else { return };
    let before = text.clone();
    let p = ui.input.mouse;
    let anchor = *ui.state::<Option<pn_ui::prelude::Rect>>(NOTE).get_or_insert(rect(p.x, p.y, 1.0, 1.0));
    let mut end = None;
    ui.popup(NOTE, &PopupOpts::new(anchor, 280.0).side(Side::Below).pad(8.0).height(92.0), |ui| {
        let a = ui.area();
        let f = TextField::new("note").multiline(72.0, 72.0).at(a).held().show(ui, &mut text);
        if !ui.has_focus(f.id) && !f.ended && !f.cancelled && text == before {
            ui.set_focus(f.id, false);
        }
        if f.ended || f.cancelled {
            end = Some(f.ended && !f.cancelled);
        }
    });
    match end {
        Some(keep) => {
            if keep {
                let a = addrs(s, &v, Kind::Media);
                let label = ui.cmds.label("object.note");
                if s.run(ui, "media_set", json!({"op": "set", "ids": a, "values": {"notes": text.trim()}, "label": label})).is_none() {
                    // refused: the field has the text again and says why
                    s.media.note = Some((v, text));
                    return;
                }
            }
            ui.close_popup(NOTE);
            ui.remove_state::<Option<pn_ui::prelude::Rect>>(NOTE);
        }
        None => s.media.note = Some((v, text)),
    }
}

// ------------------------------------------------------------------ object verbs
/// A verb that a list or a menu took.
pub fn object(s: &mut Session, ui: &mut Ui, id: &str) {
    super::answered(s, ui, id, |s, ui| {
        if !super::object::run(s, ui, id, CmdPhase::Press) {
            run(s, ui, id, CmdPhase::Press);
        }
    })
}
fn trash_of(p: &Project) -> Option<Id> {
    p.bins.iter().find(|b| b.trash).map(|b| b.id)
}
/// Is an object of the pool in the Trash?
pub fn trashed(p: &Project, o: &Obj) -> bool {
    let bin = match o {
        Obj::Media(i) => p.media.get(i).map(|m| m.bin),
        Obj::Timeline(i) => p.seq(*i).map(|q| q.bin),
        Obj::Bin(i) => p.bins.iter().find(|b| b.id == *i && !b.trash).map(|b| b.parent),
        _ => None,
    };
    bin.is_some_and(|b| b != 0 && p.trashed_bins().contains(&b))
}
/// Verbs whose availability the browser knows.
const OWN_VERBS: [&str; 17] = [
    "object.remove",
    "object.removeClose",
    "object.enable",
    "object.reset",
    "object.duplicate",
    "object.copy",
    "object.cut",
    "object.paste",
    "object.pasteInsert",
    "object.pasteOnto",
    "object.nudgeBack",
    "object.nudgeForward",
    "object.nudgeBackFine",
    "object.nudgeForwardFine",
    "object.nudgeBackStepped",
    "object.nudgeForwardStepped",
    "object.edit",
];
/// Does a verb apply to these objects of the browser? The reason is for people.
pub fn available(s: &Session, id: &str, v: &[Obj]) -> Result<(), String> {
    let no = || Err(format!("{} {}", tr("reason.not_for").text, v.first().map_or("", |o| o.kind().name())));
    let p = &s.f.p;
    match v.first() {
        Some(Obj::File(_)) => match id {
            "object.copy" | "object.open" | "object.address" => Ok(()),
            _ => Err(tr("reason.files_stay").text.into()),
        },
        Some(Obj::Media(_)) => match id {
            "object.solo" => no(),
            x if x.starts_with("object.nudge") && !s.media.manual => Err(tr("reason.manual_order").text.into()),
            "object.paste" | "object.pasteInsert" if !copied(s, &["media", "bin", "timeline"]) => Err(tr("reason.nothing_copied").text.into()),
            "object.pasteOnto" if !copied(s, &["media"]) => Err(tr("reason.nothing_copied").text.into()),
            _ => Ok(()),
        },
        Some(Obj::Bin(b)) => {
            let own = p.bins.iter().find(|x| x.id == *b);
            match id {
                "object.open" | "object.address" | "object.why" => Ok(()),
                "object.paste" | "object.pasteInsert" if !copied(s, &["media", "bin", "timeline"]) => Err(tr("reason.nothing_copied").text.into()),
                "object.paste" | "object.pasteInsert" => Ok(()),
                "object.pasteOnto" if !copied(s, &["bin"]) => Err(tr("reason.nothing_copied").text.into()),
                "object.remove" | "object.removeClose" if own.is_some() && trashed(p, &v[0]) => Err(tr("reason.empty_trash").text.into()),
                "object.edit" | "object.remove" | "object.removeClose" | "object.label" | "object.enable" | "object.copy" | "object.cut" | "object.duplicate" | "object.pasteOnto" if own.is_some_and(|x| !x.trash) => Ok(()),
                x if x.starts_with("object.nudge") && own.is_some_and(|x| !x.trash) => Ok(()),
                "object.reset" => Ok(()),
                "object.remove" | "object.removeClose" if own.is_some_and(|x| x.trash) => Ok(()),
                "object.solo" | "object.note" => no(),
                // bins that Pounce fills, the master bin, the Trash
                _ => Err(tr("reason.own_bin").text.into()),
            }
        }
        Some(Obj::Timeline(_)) => match id {
            "object.solo" | "object.pasteOnto" | "object.label" | "object.note" => no(),
            "object.paste" | "object.pasteInsert" if !copied(s, &["media", "bin", "timeline"]) => Err(tr("reason.nothing_copied").text.into()),
            _ => Ok(()),
        },
        Some(Obj::Lut(_)) => match id {
            "object.solo" | "object.label" | "object.note" => no(),
            "object.cut" => Err(tr("reason.copy_instead").text.into()),
            "object.paste" | "object.pasteInsert" | "object.pasteOnto" if !copied(s, &["lut"]) => Err(tr("reason.nothing_copied").text.into()),
            _ => Ok(()),
        },
        Some(Obj::Preset(x)) if x.starts_with(crate::favourites::GRADE) => match id {
            "object.open" | "object.address" | "object.enable" | "object.reset" | "object.remove" | "object.removeClose" => Ok(()),
            x if x.starts_with("object.nudge") => Ok(()),
            _ => no(),
        },
        Some(Obj::Preset(x)) => match id {
            "object.solo" | "object.label" | "object.note" | "object.why" => no(),
            "object.cut" => Err(tr("reason.copy_instead").text.into()),
            "object.remove" | "object.removeClose" if x.starts_with("own:") => Ok(()),
            "object.paste" | "object.pasteInsert" if !copied(s, &["preset", "fx"]) => Err(tr("reason.nothing_copied").text.into()),
            "object.pasteOnto" if !x.starts_with("own:") => Err(tr("reason.delivered").text.into()),
            "object.pasteOnto" if !copied(s, &["preset", "fx"]) => Err(tr("reason.nothing_copied").text.into()),
            _ => Ok(()),
        },
        Some(Obj::Still(_)) => match id {
            "object.remove" | "object.removeClose" | "object.edit" | "object.open" | "object.address" => Ok(()),
            _ => no(),
        },
        _ => Ok(()),
    }
}
/// Verbs of files, bins, media, looks and presets (GT-3). False: not one of them.
pub fn object_verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj]) -> bool {
    let Some(kind) = v.first().map(Obj::kind) else { return false };
    if !matches!(kind, Kind::File | Kind::Bin | Kind::Media | Kind::Lut | Kind::Still | Kind::Preset | Kind::Timeline) || !id.starts_with("object.") {
        return false;
    }
    if let Err(e) = available(s, id, v) {
        let hint = format!("{}: {e}", ui.cmds.label(id));
        ui.set_hint(&hint);
        return true;
    }
    if matches!(id, "object.remove" | "object.removeClose") && v.len() == 1 && crate::photo_albums::keeps(s, ui, &v[0]) {
        return true;
    }
    let a: Vec<String> = v.iter().map(|o| s.addr(o)).collect();
    let name = if v.len() == 1 { crate::favourites::name(s, &v[0]) } else { format!("{} {}", v.len(), kind.name()) };
    let label = format!("{} · {name}", ui.cmds.label(id));
    match (id, kind) {
        ("object.open", _) => open(s, ui, &v[0].clone()),
        ("object.edit", _) => {
            // no list shows it: the pool does
            reveal(s, ui, v[0].clone());
        }
        ("object.remove" | "object.removeClose", Kind::Media) => {
            let inside = v.iter().all(|o| trashed(&s.f.p, o));
            s.run(ui, "media_set", json!({"op": if inside { "remove" } else { "trash" }, "ids": a, "label": label}));
        }
        ("object.enable", Kind::Media) => {
            let on = v.iter().any(|o| matches!(o, Obj::Media(i) if s.f.p.media.get(i).is_some_and(|m| m.rating >= 0)));
            s.run(ui, "media_set", json!({"op": "set", "ids": a, "values": {"rating": if on { -1 } else { 0 }}, "label": label}));
        }
        ("object.reset", Kind::Media) => {
            let ops = json!([
                {"tool": "media_set", "args": {"op": "set", "ids": a, "values": {"color_space": "auto", "range": "auto", "exposure": 0.0}}},
                {"tool": "media_set", "args": {"op": "transform", "ids": a, "mode": "inherit"}},
            ]);
            s.run(ui, "batch", json!({"ops": ops, "label": label}));
        }
        ("object.copy" | "object.cut", Kind::Media | Kind::Bin | Kind::Timeline) => {
            put(s, ui, json!({"pounce": "pool", "items": a, "cut": id == "object.cut", "opened": s.app.engine.doc.opened()}));
            ui.set_hint(&label);
        }
        ("object.copy", Kind::Lut | Kind::Preset) => {
            let k: Vec<String> = v.iter().filter_map(crate::browser::apply::key_of).collect();
            put(s, ui, json!({"pounce": "presets", "keys": k}));
            ui.set_hint(&label);
        }
        ("object.paste" | "object.pasteInsert", Kind::Media | Kind::Bin | Kind::Timeline) => paste(s, ui, v),
        ("object.pasteOnto", Kind::Media) => paste_onto(s, ui, &a, &label),
        ("object.pasteOnto", Kind::Bin) => {
            let Some(b) = items(s, "bin").first().and_then(|i| s.f.p.bins.iter().find(|b| b.id == *i)).cloned() else { return true };
            let ops: Vec<Value> = a.iter().map(|x| json!({"tool": "media_set", "args": {"op": "bin_set", "bin": x, "enabled": !b.off, "color": crate::browser::card::label_id(b.label)}})).collect();
            s.run(ui, "batch", json!({"ops": ops, "label": label}));
        }
        ("object.paste" | "object.pasteInsert", Kind::Lut | Kind::Preset) => paste_library(s, ui, v),
        ("object.pasteOnto", Kind::Lut) => {
            let mix = keys(s).iter().find_map(|k| k.strip_prefix("lut:").map(|p| pn_engine::library::shelf().mix(p))).unwrap_or(1.0);
            library(s, ui, json!({"op": "set", "keys": keys_of(v), "mix": mix}));
        }
        ("object.pasteOnto", Kind::Preset) => {
            for k in keys_of(v) {
                let (base, _) = crate::browser::apply::resolve(&k);
                match copied_values(s, &base) {
                    Some(x) => {
                        library(s, ui, json!({"op": "set", "keys": [k], "values": x}));
                    }
                    None => ui.set_hint(tr("reason.other_type").text),
                }
            }
        }
        ("object.duplicate", Kind::Lut | Kind::Preset) => {
            let calls = keys_of(v).iter().map(|k| copy_of(s, k)).collect();
            made(s, ui, calls);
        }
        ("object.nudgeBack" | "object.nudgeForward" | "object.nudgeBackFine" | "object.nudgeForwardFine" | "object.nudgeBackStepped" | "object.nudgeForwardStepped", Kind::Lut | Kind::Preset) => place(s, ui, id, v),
        ("object.nudgeBack" | "object.nudgeForward" | "object.nudgeBackFine" | "object.nudgeForwardFine" | "object.nudgeBackStepped" | "object.nudgeForwardStepped", Kind::Bin) => {
            let n = if id.ends_with("Stepped") { 1 << 40 } else { 1 };
            let by: i64 = if id.contains("Back") { -n } else { n };
            let label = format!("{} · {name}", tr("browser.order"));
            s.run(ui, "media_set", json!({"op": "order", "ids": a, "by": by, "label": label}));
        }
        ("object.duplicate", Kind::Media | Kind::Bin) => {
            if let Some(o) = s.run(ui, "media_set", json!({"op": "duplicate", "ids": a, "label": label})) {
                take_made(s, ui, &o.json);
            }
        }
        ("object.note", Kind::Media) => {
            let text = v.first().and_then(|o| if let Obj::Media(i) = o { s.f.p.media.get(i) } else { None }).map(|m| m.notes.clone()).unwrap_or_default();
            s.media.note = Some((v.to_vec(), text));
            ui.open_popup(NOTE, WidgetId::NONE);
        }
        ("object.nudgeBack" | "object.nudgeForward" | "object.nudgeBackFine" | "object.nudgeForwardFine" | "object.nudgeBackStepped" | "object.nudgeForwardStepped", Kind::Media) => {
            let n = if id.ends_with("Stepped") { 1 << 40 } else { 1 };
            let by: i64 = if id.contains("Back") { -n } else { n };
            let label = format!("{} · {name}", tr("browser.order"));
            s.run(ui, "media_set", json!({"op": "order", "ids": a, "by": by, "label": label}));
        }
        ("object.enable", Kind::Bin) => {
            let on = v.iter().any(|o| matches!(o, Obj::Bin(i) if s.f.p.bins.iter().any(|b| b.id == *i && !b.off)));
            let ops: Vec<Value> = a.iter().map(|x| json!({"tool": "media_set", "args": {"op": "bin_set", "bin": x, "enabled": !on}})).collect();
            s.run(ui, "batch", json!({"ops": ops, "label": label}));
        }
        ("object.enable", Kind::Timeline) => {
            let on = v.iter().any(|o| matches!(o, Obj::Timeline(i) if s.f.p.seq(*i).is_some_and(|q| !q.off)));
            s.run(ui, "param_set", json!({"targets": a, "values": {"enabled": !on}, "label": label}));
        }
        ("object.reset", Kind::Timeline) => {
            s.run(ui, "param_set", json!({"targets": a, "values": {"size": null, "rate": null, "start_timecode": null, "drop_frame": null, "sample_rate": null, "enabled": null}, "label": label}));
        }
        ("object.reset", Kind::Bin) => {
            ui.post(ResetView);
            let ops: Vec<Value> = v
                .iter()
                .filter(|o| matches!(o, Obj::Bin(i) if s.f.p.bins.iter().any(|b| b.id == *i && !b.trash && (b.off || b.label != LabelColor::None))))
                .map(|o| json!({"tool": "media_set", "args": {"op": "bin_set", "bin": s.addr(o), "enabled": true, "color": "none"}}))
                .collect();
            if !ops.is_empty() {
                s.run(ui, "batch", json!({"ops": ops, "label": label}));
            }
        }
        // a look that is off is skipped by previews and by the keys
        ("object.enable", Kind::Lut | Kind::Preset) => {
            let on = v.iter().any(|o| !crate::browser::apply::off(ui, o));
            for o in v {
                crate::browser::apply::set_off(ui, o, on);
            }
        }
        ("object.reset", Kind::Lut | Kind::Preset) => {
            for o in v {
                crate::browser::apply::set_off(ui, o, false);
            }
            library(s, ui, json!({"op": "reset", "keys": keys_of(v)}));
        }
        ("object.remove" | "object.removeClose", Kind::Lut) => {
            s.sel.clear();
            let keys = keys_of(v);
            background_then(s, ui, &label, "lut", "library", json!({"op": "remove", "keys": keys}), After::LutsRemoved(keys));
        }
        ("object.why", Kind::Lut) => {
            if let Some(Obj::Lut(p)) = v.first() {
                s.media.why = Some(p.to_string());
                ui.open_popup(WHY, WidgetId::NONE);
            }
        }
        ("object.why", Kind::Media) => ui.post(ShowColour(s.ids(Kind::Media))),
        ("object.remove" | "object.removeClose", Kind::Bin) => {
            let t = trash_of(&s.f.p);
            if v.iter().any(|o| matches!(o, Obj::Bin(i) if Some(*i) == t)) {
                empty_trash(s, ui);
            } else {
                // with what it holds
                s.run(ui, "media_set", json!({"op": "trash", "ids": a, "label": label}));
            }
        }
        // out of the favourites; what is delivered stays, what is one's own goes
        ("object.remove" | "object.removeClose", Kind::Preset) if !v.iter().any(|o| matches!(o, Obj::Preset(x) if x.starts_with(crate::favourites::GRADE))) => {
            let starred = crate::browser::apply::starred(ui);
            let own: Vec<String> = keys_of(v).into_iter().filter(|k| k.starts_with("own:") || ["generator:", "fx:", "transition:"].iter().find_map(|p| k.strip_prefix(p)).is_some_and(|x| x.starts_with(crate::objects::TEMPLATE))).collect();
            let mut done = false;
            for o in v.iter().filter(|o| crate::browser::apply::key_of(o).is_some_and(|k| starred.contains(&k))) {
                crate::browser::apply::star(ui, o);
                done = true;
            }
            if !own.is_empty() {
                s.sel.clear();
                if library(s, ui, json!({"op": "remove", "keys": own})).is_some() {
                    super::taken::push(s, own);
                    let undo = ui.cmds.get("library.undo").map_or("", |d| d.name());
                    s.toast(ui, Toast::new(ToastKind::Ok, trf("browser.preset_removed", &[("name", &name)])).action(undo, "library.undo"));
                }
            } else if !done {
                ui.set_hint(&format!("{}: {}", ui.cmds.label(id), tr("reason.delivered").text));
            }
        }
        ("object.remove" | "object.removeClose", Kind::Preset) => {
            let ops: Vec<Value> = v
                .iter()
                .filter_map(|o| if let Obj::Preset(x) = o { x.strip_prefix(crate::favourites::GRADE).map(str::to_string) } else { None })
                .map(|p| json!({"tool": "grade", "args": {"op": "saved_remove", "path": p}}))
                .collect();
            s.run(ui, "batch", json!({"ops": ops, "label": label}));
        }
        ("object.remove" | "object.removeClose", Kind::Timeline) => {
            if v.iter().all(|o| trashed(&s.f.p, o)) {
                each(s, ui, &a, "timeline", "timeline", "delete", &label);
            } else if s.run(ui, "media_set", json!({"op": "trash", "ids": a, "label": label})).is_some() {
                super::answer::removed(s, ui);
            }
        }
        ("object.duplicate", Kind::Timeline) => each(s, ui, &a, "timeline", "timeline", "duplicate", &label),
        ("object.copy", Kind::File) => ui.plat.set_clipboard_text(&a.join("\n")),
        ("object.address", _) => ui.plat.set_clipboard_text(&a.join(" ")),
        // stills: the verbs of their own area
        _ => return false,
    }
    true
}
/// The same operation on several objects is one step.
fn each(s: &mut Session, ui: &mut Ui, addrs: &[String], tool: &str, key: &str, op: &str, label: &str) {
    let ops: Vec<Value> = addrs.iter().map(|x| json!({"tool": tool, "args": {"op": op, key: x}})).collect();
    s.run(ui, "batch", json!({"ops": ops, "label": label}));
}
/// Open (GT-1): brings the object into work.
pub fn open(s: &mut Session, ui: &mut Ui, o: &Obj) {
    match o {
        Obj::Media(i) => {
            s.click(o.clone(), None);
            s.show_source(*i);
        }
        Obj::Bin(b) => ui.post(crate::browser::pool::OpenBin(*b)),
        Obj::File(f) => ui.post(crate::browser::files::OpenFile(f.to_string())),
        Obj::Timeline(i) => {
            let label = format!("{} · {}", ui.cmds.label("object.open"), s.name(o));
            s.run(ui, "timeline", json!({"op": "activate", "timeline": format!("timeline:{i}"), "label": label}));
        }
        o => crate::browser::apply::open(s, ui, o),
    }
}
pub fn empty_trash(s: &mut Session, ui: &mut Ui) {
    if trash_of(&s.f.p).is_none() {
        return;
    }
    let label = tr("browser.empty_trash").text;
    if let Some(o) = s.run(ui, "media_set", json!({"op": "trash_empty", "label": label})) {
        let n = o.json["in_use"].as_array().map_or(0, Vec::len);
        if n > 0 {
            s.toast(ui, Toast::new(ToastKind::Info, trf("browser.trash_kept", &[("n", &n.to_string())])));
        }
    }
}
// ------------------------------------------------------------------ clipboard
/// Onto the clipboard, where it is text that an agent can read (G-32).
fn put(s: &mut Session, ui: &mut Ui, v: Value) {
    ui.plat.set_clipboard_text(&v.to_string());
    s.app.set_clipboard(v);
}
/// Is one of these on the clipboard: media, bin, timeline, lut, preset, fx?
fn copied(s: &Session, kinds: &[&str]) -> bool {
    let c = s.app.clipboard();
    match c["pounce"].as_str() {
        Some("pool") => c["items"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|x| kinds.contains(&x.split(':').next().unwrap_or(""))),
        Some("presets") => c["keys"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|x| kinds.contains(&if x.starts_with("lut:") { "lut" } else { "preset" })),
        Some("fx") => kinds.contains(&"fx"),
        _ => false,
    }
}
/// Ids of one kind on the clipboard.
fn items(s: &Session, kind: &str) -> Vec<Id> {
    let c = s.app.clipboard();
    c["items"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(|x| x.split_once(':')).filter(|x| x.0 == kind).filter_map(|x| x.1.parse().ok()).collect()
}
/// Library items on the clipboard.
fn keys(s: &Session) -> Vec<String> {
    let c = s.app.clipboard();
    c["keys"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}
fn keys_of(v: &[Obj]) -> Vec<String> {
    v.iter().filter_map(crate::browser::apply::key_of).collect()
}
/// Values on the clipboard for a preset of this type ("fx:gaussian_blur").
fn copied_values(s: &Session, base: &str) -> Option<Value> {
    let c = s.app.clipboard();
    if c["pounce"] == "fx" {
        let t = base.split_once(':')?.1;
        return c["fx"].as_array()?.iter().find(|x| x["type"] == t).map(|x| x["values"].clone());
    }
    keys(s).iter().map(|k| crate::browser::apply::resolve(k)).find(|x| x.0 == base).map(|x| Value::Object(x.1))
}
/// A change of the library; what is wrong is said.
pub(crate) fn library(s: &mut Session, ui: &mut Ui, a: Value) -> Option<Value> {
    match s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "library", a) {
        Ok(o) => {
            ui.relayout();
            Some(o.json)
        }
        Err(e) => {
            s.toast(ui, Toast::new(ToastKind::Error, format!("{e:#}")));
            None
        }
    }
}
/// A name for a look or a preset; without one it has its own again.
pub fn name_item(s: &mut Session, ui: &mut Ui, o: &Obj, name: &str) {
    if let Some(k) = crate::browser::apply::key_of(o) {
        library(s, ui, json!({"op": "set", "keys": [k], "name": name}));
    }
}
/// The strength a LUT is applied with.
pub fn set_mix(s: &mut Session, ui: &mut Ui, path: &str, mix: f32) {
    library(s, ui, json!({"op": "set", "keys": [format!("lut:{path}")], "mix": mix}));
}
/// A change of the library that makes items: they are the selection.
fn made(s: &mut Session, ui: &mut Ui, calls: Vec<Value>) {
    let mut v: Vec<Obj> = vec![];
    for a in calls {
        let Some(o) = library(s, ui, a) else { continue };
        let keys = o["key"].as_str().into_iter().chain(o["made"].as_array().into_iter().flatten().filter_map(Value::as_str));
        v.extend(keys.map(crate::browser::apply::from_key));
    }
    if let Some(l) = v.last().cloned() {
        s.sel.set(v);
        s.sel.lead = Some(l.clone());
        s.sel.anchor = Some(l);
        s.hold();
    }
}
/// A second one of a library item. It has the name that is shown, in the language that is shown.
fn copy_of(s: &Session, key: &str) -> Value {
    let mut a = json!({"op": "duplicate", "keys": [key]});
    // a LUT file has the name of its file; that of a delivered look would be its id
    if !key.starts_with("lut:") || key.starts_with("lut:builtin:") {
        a["name"] = json!(crate::browser::apply::name(s, &crate::browser::apply::from_key(key)));
    }
    a
}
/// A copied LUT is a file in the open folder of the library; a copied preset or effect is a preset of one's own.
fn paste_library(s: &mut Session, ui: &mut Ui, v: &[Obj]) {
    let c = s.app.clipboard();
    if c["pounce"] == "fx" {
        let calls = c["fx"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| {
                let t = x["type"].as_str().unwrap_or("");
                let k = if pn_model::schemas::video_fx(t).is_some() { "fx" } else { "afx" };
                let name = preset_name(&format!("{k}:{t}"));
                json!({"op": "save", "type": format!("{k}:{t}"), "values": x["values"], "name": name})
            })
            .collect();
        return made(s, ui, calls);
    }
    let luts = matches!(v.first(), Some(Obj::Lut(_)));
    let k: Vec<String> = keys(s).into_iter().filter(|k| k.starts_with("lut:") == luts).collect();
    let mut calls: Vec<Value> = k.iter().map(|k| copy_of(s, k)).collect();
    if let Some(Obj::Lut(p)) = v.first() {
        let root = pn_engine::looks::library_folder();
        let dir = std::path::Path::new(&**p).parent().filter(|d| d.starts_with(&root)).map(|d| d.to_path_buf()).unwrap_or(root);
        calls.iter_mut().for_each(|a| a["folder"] = json!(dir));
    }
    made(s, ui, calls);
}
/// One place up or down in the section that is shown.
fn place(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj]) {
    let Some(first) = v.first() else { return };
    // the groups of favourites and recent things have an order of their own: the section of the item itself
    let Some(mut l) = s.media.sections.iter().rev().find(|x| x.contains(first)).cloned() else { return };
    let moved: Vec<Obj> = l.iter().filter(|o| v.contains(o)).cloned().collect();
    let at = l.iter().position(|o| v.contains(o)).unwrap_or(0);
    l.retain(|o| !v.contains(o));
    let to = match (id.ends_with("Stepped"), id.contains("Back")) {
        (true, true) => 0,
        (true, false) => l.len(),
        (_, true) => at.saturating_sub(1),
        (_, false) => (at + 1).min(l.len()),
    };
    l.splice(to..to, moved);
    library(s, ui, json!({"op": "order", "keys": keys_of(&l)}));
}
/// The bin that is selected, alone, when it is one of the project and not its Trash; with nothing selected the one that is open.
fn own_bin(s: &Session) -> Option<Id> {
    let own = |i: Id| s.f.p.bins.iter().any(|b| b.id == i && !b.trash).then_some(i);
    match s.subjects()[..] {
        [Obj::Bin(i)] => own(i),
        [] => own(s.media.bin),
        _ => None,
    }
}
/// The bin that is selected, else the one that is open.
fn reel_bin(s: &Session) -> Option<Id> {
    match s.subjects()[..] {
        [Obj::Bin(i)] => Some(i),
        _ => Some(s.media.bin),
    }
}
/// What a duplicate or a paste made is selected.
fn take_made(s: &mut Session, ui: &mut Ui, out: &Value) {
    let id = |v: &Value| v.as_u64().or_else(|| v.as_str().and_then(|t| t.rsplit(':').next()).and_then(|t| t.parse::<Id>().ok()));
    let of = |k: &str, f: fn(Id) -> Obj| out[k].as_array().into_iter().flatten().filter_map(id).map(f).collect::<Vec<Obj>>();
    let mut v = of("media", Obj::Media);
    if v.is_empty() {
        v = of("bins", Obj::Bin);
    }
    if v.is_empty() {
        v = of("timelines", Obj::Timeline);
    }
    if let Some(l) = v.first().cloned() {
        s.sel.set(v);
        s.sel.lead = Some(l.clone());
        s.sel.anchor = Some(l.clone());
        s.hold();
        ui.post(Reveal(l));
    }
}
/// What was cut moves into the bin that is open, what was copied is there a second time.
pub fn paste(s: &mut Session, ui: &mut Ui, v: &[Obj]) {
    let c = s.app.clipboard();
    // from another project that is open: with all that it needs
    if c["opened"].as_u64().is_some_and(|n| n != s.app.engine.doc.opened()) || c["content"].is_object() && c["project"] != *s.f.p.uuid {
        let bin = match v.first() {
            Some(Obj::Bin(b)) if !smart::is(*b) => *b,
            _ => s.media.bin,
        };
        let label = ui.cmds.label("object.paste");
        let to = if bin == 0 || smart::is(bin) { json!(0) } else { json!(format!("bin:{bin}")) };
        if let Some(o) = s.run(ui, "project", json!({"op": "paste", "bin": to, "label": label})) {
            take_made(s, ui, &o.json)
        }
        return;
    }
    let (cut, p) = (c["cut"] == true, s.f.p.clone());
    let ids: Vec<String> = c["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|x| match x.split_once(':').map(|(k, i)| (k, i.parse::<Id>().unwrap_or(0))) {
            Some(("media", i)) => p.media.contains_key(&i),
            Some(("bin", i)) => p.bins.iter().any(|b| b.id == i),
            Some(("timeline", i)) => p.seq(i).is_some(),
            _ => false,
        })
        .map(str::to_string)
        .collect();
    if ids.is_empty() {
        return ui.set_hint(tr("reason.nothing_copied").text);
    }
    // into the bin that is selected, unless that is what is copied: then beside it
    let bin = match v.first() {
        Some(o @ Obj::Bin(b)) if !smart::is(*b) && !ids.contains(&s.addr(o)) => *b,
        Some(Obj::Bin(b)) => p.bins.iter().find(|x| x.id == *b).map_or(0, |x| x.parent),
        _ => s.media.bin,
    };
    let to = if bin == 0 { json!(0) } else { json!(format!("bin:{bin}")) };
    let label = ui.cmds.label("object.paste");
    if cut {
        if s.run(ui, "media_set", json!({"op": "bin_move", "ids": ids, "bin": to, "label": label})).is_some() {
            s.app.set_clipboard(Value::Null);
        }
    } else if let Some(o) = s.run(ui, "media_set", json!({"op": "duplicate", "ids": ids, "bin": to, "label": label})) {
        take_made(s, ui, &o.json);
    }
}
/// Label, rating and overrides of the copied item.
fn paste_onto(s: &mut Session, ui: &mut Ui, a: &[String], label: &str) {
    let Some(m) = items(s, "media").first().and_then(|i| s.f.p.media.get(i)).cloned() else { return };
    let space = if m.color_space_override.is_empty() { "auto".into() } else { m.color_space_override.clone() };
    let range = match m.range_override {
        None => "auto",
        Some(false) => "video",
        Some(true) => "full",
    };
    let values = json!({"rating": m.rating, "label": crate::browser::card::label_id(m.label), "color_space": space, "range": range, "exposure": m.exposure});
    let pl = &m.pipeline;
    let mode = serde_json::to_value(pl.mode).unwrap_or(json!("inherit"));
    let mut t = json!({"op": "transform", "ids": a, "mode": mode});
    if !pl.lut.is_empty() {
        t["lut"] = json!(pl.lut);
    }
    if !pl.look.is_empty() {
        t["look"] = json!(pl.look);
    }
    let ops = json!([{"tool": "media_set", "args": {"op": "set", "ids": a, "values": values}}, {"tool": "media_set", "args": t}]);
    s.run(ui, "batch", json!({"ops": ops, "label": label}));
}
pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("reason.one_media", "Select one media item", "请选择一个媒体"),
    ("reason.no_other_rate", "Already the rate of the timeline", "与时间线帧率相同"),
    ("reason.no_subclip", "Select a subclip", "请选择子片段"),
    ("media.subclips", "{n} in the pool", "媒体池中新增 {n} 个"),
    ("reason.no_proxy_needed", "Every clip has a proxy", "所有片段都有代理"),
    ("reason.no_numbered", "No numbered pictures came one by one", "没有逐张导入的编号图片"),
    ("photos.person", "The photo library is the person's: they pick from it themselves", "照片图库属于使用者本人，只能由本人选取"),
    ("photos.failed", "{n} could not be read from the photo library", "有 {n} 项无法从照片图库读取"),
    ("reason.no_words", "Transcribe them first: takes are compared by what is said", "请先转写：各条按所说内容比对"),
    ("reason.no_files", "No files are selected", "没有选中文件"),
    ("reason.files_stay", "Pounce does not change files on disks", "Pounce 不改动磁盘上的文件"),
    ("reason.manual_order", "Sort by manual order first", "请先按手动顺序排序"),
    ("reason.empty_trash", "Empty the Trash to remove it for good", "清空废纸篓才会彻底移除"),
    ("reason.delivered", "It is part of Pounce and stays; ⌘D makes one of your own", "这是 Pounce 自带的，不会改动；按 ⌘D 复制为自己的预设"),
    ("reason.other_type", "The clipboard has the settings of something else", "剪贴板上是另一种预设的设置"),
    ("reason.copy_instead", "Looks and presets are copied, not cut", "风格和预设只能拷贝，不能剪切"),
    ("reason.own_bin", "Pounce fills this bin by itself", "此素材箱由 Pounce 自动维护"),
    ("reason.gone", "This preset is not in the library", "风格库中没有此预设"),
    ("reason.nothing_copied", "Nothing was copied", "没有拷贝任何内容"),
];
