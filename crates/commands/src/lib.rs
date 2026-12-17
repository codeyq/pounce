//! The single command registry: GUI actions, CLI and MCP tools are callers of the same `ToolDef`s.
#![forbid(unsafe_code)]
pub mod activity;
pub mod audit;
pub mod steps;
pub mod strip;
pub mod tiles;
pub mod cloud;
pub mod covers;
pub mod sharing;
pub mod together;
pub mod undo;
pub mod updates;
pub mod args;
pub mod balance;
mod applies;
pub mod bound;
pub mod budget;
mod ducking;
mod keyed;
mod named_media;
mod nested;
mod shared;
mod check;
/// The range of a number that a tool takes (tool, argument), as its schema has it.
pub use check::range as number_range;
pub mod assistants;
pub mod diagnostics;
pub mod diff;
mod diff_comp;
pub mod difference;
pub mod empties;
pub mod by_network;
pub mod calibration;
pub mod chat;
mod cost;
pub mod control;
pub mod doors;
mod drafts;
pub mod doubt;
pub mod errors;
pub mod events;
pub mod examples;
mod foreign_facts;
pub mod files;
pub mod flashes;
mod follows;
pub mod help;
mod help_zh;
pub mod heard;
pub mod hooks;
pub mod look_space;
pub mod makers;
mod meant;
pub mod key_pick;
pub mod nearest;
pub mod others;
mod otherwise;
pub mod part;
pub mod permit;
pub mod printer;
pub mod question;
pub mod recent;
pub mod partial;
mod peaks;
mod responses;
mod reasons;
pub mod providers;
pub mod review_service;
pub mod refused;
mod rehearse;
pub mod replay;
pub mod remote;
mod returns;
pub mod scan;
pub mod pattern;
pub mod rights;
pub mod rolling;
pub mod panels;
pub mod scopes;
pub mod secrets;
pub mod scripts;
mod sound_file;
mod ripple;
mod size;
pub mod there;
pub mod tools;
pub(crate) mod unsaved;
mod undone;
pub use tools::everyday::pan_parts;
/// A bin as one continuous clip.
pub mod reel {
    pub use crate::tools::story::reel::{ORDERS, Piece, find, sources, tape};
}
mod spaces_came;
mod unheard;
mod uses;
pub use uses::unread;
pub mod value;
pub mod versions;
pub mod why;
mod windows;
pub mod words;

pub use args::*;
pub use check::MEMBERS;
pub use pn_engine::query::Query as Search;
pub use pn_interchange::report::lists;
pub use tools::{clip_answers, event_is};
/// The note of a take of a multicam angle that is what its camera recorded itself (`multicam op=originals`).
pub const ORIGINAL: &str = "camera original";
use parking_lot::{Mutex, RwLock};
use pn_base::*;
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::sync::Arc;

/// Implemented by the GUI so that agents can see and drive it.
pub trait UiHost: Send + Sync {
    fn control(&self, op: &str, args: &Value) -> Result<Value>;
    /// (description, PNG/JPEG bytes, mime)
    fn snapshot(&self, args: &Value) -> Result<(Value, Vec<u8>, &'static str)>;
    fn selection(&self) -> Vec<Id>;
}
/// How long a call waits for what lies on the disk; what takes longer is known by the next one.
pub(crate) const LOOK: std::time::Duration = std::time::Duration::from_secs(2);
/// The same for calls that are about it.
pub(crate) const LOOK_CLOSELY: std::time::Duration = std::time::Duration::from_secs(5);
pub struct App {
    pub engine: Arc<Engine>,
    /// Its number in this process, from 1: what agents make belongs to it.
    pub(crate) session: u64,
    pub ui: RwLock<Option<Arc<dyn UiHost>>>,
    /// Settings of the application on this Mac.
    pub prefs: RwLock<Option<Arc<dyn tools::prefs::PrefsHost>>>,
    /// Projects that were open on this Mac.
    pub recent: recent::Recents,
    pub started: std::time::Instant,
    /// What agents did and are doing.
    pub activity: activity::Activity,
    /// Others who edit the same project.
    pub together: together::Together,
    /// A film that is shared goes along with the others by itself.
    pub along: sharing::Along,
    /// What happened, for those who follow it.
    pub events: Arc<events::Events>,
    /// `keyframe op=auto`.
    pub(crate) auto_key: std::sync::atomic::AtomicBool,
    clipboard: Mutex<Value>,
    /// What was done to every photo, also before the project was opened.
    pub past: Arc<tools::photo_past::Past>,
    /// Photos whose white balance Auto gave.
    pub white_autos: tools::photo_white::Autos,
    /// What is worked on that is not in the project yet.
    pub(crate) drafts: drafts::Drafts,
    last_notes: Mutex<Vec<String>>,
    /// The commit that the application is built from; empty when it does not say.
    pub commit: std::sync::OnceLock<&'static str>,
    /// What agents of this session may do without being asked about (`rights`).
    pub(crate) rights: Mutex<std::collections::HashSet<rights::Right>>,
    /// Agents of what Cargo starts write into the folder that it builds in (`pn_base::person::given`). A test of what they write where switches it off.
    pub with_cargo: std::sync::atomic::AtomicBool,
    /// The person at the window is in the middle of something with what it shows: they write, hold a value, have a menu or a popover open, a tool is on. Said by the window; what would take the very thing
    /// away that they are at waits (a RAW that takes the place of its picture: `photo op=follow`).
    pub at_hand: std::sync::atomic::AtomicBool,
    /// The person is asked through the program that calls (`--allow ask`).
    pub(crate) asks: std::sync::atomic::AtomicBool,
    /// The command line of this session may review recipes (`--allow review`); an agent never.
    pub(crate) may_review: std::sync::atomic::AtomicBool,
    /// Who is told that a recipe came, went or was reviewed.
    pub(crate) recipes_told: RwLock<Vec<Box<dyn Fn() + Send + Sync>>>,
    /// Who is told that a plug-in of pictures came, went or was reviewed.
    pub(crate) plugs_told: RwLock<Vec<Box<dyn Fn() + Send + Sync>>>,
    /// The command line of this session may write into the settings of other programs (`--allow assistants`); an agent never.
    pub(crate) may_connect: std::sync::atomic::AtomicBool,
    /// The command line of this session may switch connections on (`--allow connections`); an agent never.
    pub(crate) may_open: std::sync::atomic::AtomicBool,
    /// What is open to devices, ports and scripts.
    pub doors: doors::Doors,
    /// What macOS lets Pounce use (`permit`).
    pub mac: RwLock<Arc<dyn permit::Mac>>,
    /// Recordings whose language was found out in this session (`language=auto`): the language of their transcript.
    pub heard_as: tools::HeardAs,
    pub updates: Arc<updates::Updates>,
    /// Control surfaces.
    pub control: control::Surfaces,
    /// The server for agents of other machines.
    pub(crate) remote: RwLock<Option<Arc<dyn remote::RemoteHost>>>,
    /// Which paired device was behind a name when it was last looked at.
    pub(crate) known: Mutex<std::collections::BTreeMap<String, String>>,
    /// Who has made which job of the queue what it is, in this session (`tools::render`).
    pub(crate) jobs_by: Mutex<std::collections::BTreeMap<String, String>>,
    /// Scripts that run.
    pub scripts: scripts::Scripts,
    /// Pages of panels that are open (script-panels).
    pub panels: parking_lot::Mutex<Vec<panels::Open>>,
    /// The assistant in the window.
    pub chat: chat::Chat,
    /// The folder that this Mac renders for, and what does so (`tools::deliver`).
    pub(crate) node: Mutex<Option<(std::path::PathBuf, std::result::Result<pn_engine::farm::Worker, std::time::Instant>)>>,
    /// What hooks did and have to show.
    pub hooks: hooks::Hooks,
    /// Projects of other programs that somebody asked for.
    pub returns: returns::Returns,
    /// This application, for what goes on behind a call.
    pub(crate) me: std::sync::OnceLock<std::sync::Weak<App>>,
    /// What programs may do at all (`scopes`): by the settings of this Mac, and of this session.
    pub(crate) limits: RwLock<scopes::Limits>,
    pub(crate) session_limits: RwLock<scopes::Limits>,
    /// Files that commands of this session wrote, as they were then.
    pub(crate) made: Mutex<std::collections::HashMap<std::path::PathBuf, files::Made>>,
    /// Project files that agents of this session put where there was none: their folders are not the project's.
    /// Projects that this session had open.
    pub(crate) met: Mutex<std::collections::HashSet<std::path::PathBuf>>,
    /// A person's edit that is seen and whose light is being measured.
    pub(crate) following: Mutex<Option<tools::found::Following>>,
    /// Which tracks have light that was measured, and which may show a timeline: asked by every edit.
    pub(crate) lit: Mutex<pn_model::by_track::ByTrack<bool>>,
    pub(crate) nests: Mutex<pn_model::by_track::ByTrack<bool>>,
    /// OpenFX plug-ins that have yet to hear of a person's edits.
    pub(crate) hears: Arc<Mutex<tools::openfx::Waiting>>,
    /// What the person asks of the replay of a run (`replay`).
    pub replay: replay::Wishes,
    /// The display that is being calibrated.
    pub calibration: calibration::Calibrations,
}
thread_local! {
    static BATCH: RefCell<Option<Project>> = const { RefCell::new(None) };
    /// Commands running on this thread, for telling an agent's call from the commands it consists of.
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    /// The running command, or the one it is part of, is a dry run.
    static DRY: Cell<bool> = const { Cell::new(false) };
    /// The open draft is one of a rehearsal: it is thrown away as a whole.
    static REHEARSED: Cell<bool> = const { Cell::new(false) };
    /// The running command.
    static TOOL: Cell<&'static str> = const { Cell::new("") };
    /// The running command may change clips on locked tracks (it replaces or retimes whole timelines, or says what a file is called now).
    static OVER_LOCKS: Cell<bool> = const { Cell::new(false) };
    /// The timeline that a call is for where it names none (`on_timeline`); 0: the open one.
    static MEANT: Cell<Id> = const { Cell::new(0) };
    /// What a person starts here is waited for (it is not paced: `App::nobody_waits`).
    static WAITED: Cell<bool> = const { Cell::new(true) };
}
/// Calls that `f` makes on this thread and that name no timeline are for this one: the one that the person sees, where somebody else has opened another meanwhile. None, or one that is not there: the open one.
pub fn on_timeline<R>(seen: Option<Id>, f: impl FnOnce() -> R) -> R {
    let was = MEANT.replace(seen.unwrap_or(0));
    let r = f();
    MEANT.set(was);
    r
}
impl App {
    /// What a person starts in `f` is work that nobody waits for (the camera look of photos that came in, behind what is shown): it goes at the pace of
    /// background work, as an agent's does.
    pub fn nobody_waits<R>(f: impl FnOnce() -> R) -> R {
        let was = WAITED.replace(false);
        let r = f();
        WAITED.set(was);
        r
    }
}

pub struct Image {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub label: String,
}
#[derive(Default)]
pub struct Out {
    pub json: Value,
    pub images: Vec<Image>,
}
impl From<Value> for Out {
    fn from(json: Value) -> Out {
        Out { json, images: vec![] }
    }
}
pub struct Ctx<'a> {
    pub progress: &'a (dyn Fn(f64, &str) + Sync),
    pub cancelled: &'a (dyn Fn() -> bool + Sync),
    pub actor: &'a str,
}
impl Ctx<'_> {
    pub fn none() -> Ctx<'static> {
        Ctx { progress: &|_, _| {}, cancelled: &|| false, actor: "cli" }
    }
}
pub type Handler = fn(&App, &Ctx, &Args) -> Result<Out>;
pub struct ToolDef {
    pub name: &'static str,
    pub title: &'static str,
    pub title_zh: &'static str,
    /// What it does + per-op arguments. Shown to the model.
    pub desc: &'static str,
    /// Always listed to clients; others are found through schema_get / command_run.
    pub core: bool,
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
    pub ops: &'static [&'static str],
    pub schema: fn() -> Value,
    pub run: Handler,
}
impl ToolDef {
    /// May run longer than a client waits for an answer (analysis of whole clips); callers run it as a job.
    pub fn slow(&self) -> bool {
        matches!(self.name, "media_analyze" | "media_ingest" | "audio_measure" | "audio_process" | "audio_units" | "light_report" | "sound_library" | "media_sync" | "motion_track" | "multicam" | "stabilize" | "lens" | "mask" | "transcribe" | "assemble" | "recipe" | "qc" | "variant" | "cover" | "media_search" | "privacy") || tools::slow(self.name)
    }
    /// The same of one call.
    pub fn slow_with(&self, a: &Value) -> bool {
        self.slow() || tools::slow_call(self.name, a)
    }
    /// It has an argument of that name.
    pub(crate) fn has(&self, arg: &str) -> bool {
        (self.schema)()["properties"].get(arg).is_some()
    }
    /// What tools/list shows: short texts and the arguments; schema_get(kind=tool) has the whole of it.
    pub fn listed(&self) -> (&'static str, Value) {
        (tools::listed::brief(self), tools::listed::schema(self))
    }
    /// Full JSON schema including op enum and the common arguments of mutating tools, without what only the interface says (`GESTURE`).
    pub fn input_schema(&self) -> Value {
        let mut s = self.whole_schema();
        if let Some(p) = s["properties"].as_object_mut() {
            p.retain(|k, _| !GESTURE.contains(&k.as_str()))
        }
        s
    }
    fn whole_schema(&self) -> Value {
        let mut s = (self.schema)();
        if !self.ops.is_empty() {
            s["properties"]["op"] = json!({"type": "string", "enum": self.ops, "description": "Action to perform."});
            match s["required"].as_array_mut() {
                Some(r) => r.insert(0, json!("op")),
                None => s["required"] = json!(["op"]),
            }
        }
        if !self.read_only {
            s["properties"]["dry_run"] =
                json!({"type": "boolean", "description": "Validate and return the semantic diff without changing anything."});
            s["properties"]["expect_rev"] =
                json!({"type": "integer", "description": "Fail if the project revision differs (optimistic concurrency)."});
            s["properties"]["label"] = json!({"type": "string", "description": "Undo label."});
        }
        s["type"] = json!("object");
        s["additionalProperties"] = json!(false);
        check::bound(self.name, &mut s);
        s
    }
}

impl App {
    pub fn new(engine: Arc<Engine>) -> Arc<App> {
        diagnostics::declare();
        pn_model::by_ai::files_are_known_by(makers::of_picture);
        tools::templates::at_start(&engine.doc);
        sharing::guard(&engine.doc);
        let hears = Arc::default();
        tools::openfx::listen(&engine, &hears);
        pn_model::guard::plug_ins_lie_in(|| {
            let units = [std::path::PathBuf::from("/"), pn_base::home_dir()].map(|d| d.join("Library/Audio/Plug-Ins"));
            pn_media::ofx::folders().into_iter().chain(pn_audio::vst3::folders()).chain(units).collect()
        });
        static SESSIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let app = Arc::new(App {
            session: SESSIONS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            together: together::Together::of(&engine.doc),
            along: Default::default(),
            events: events::Events::of(&engine),
            past: tools::photo_past::Past::of(&engine.doc),
            engine,
            ui: RwLock::new(None),
            prefs: RwLock::new(None),
            recent: Default::default(),
            started: std::time::Instant::now(),
            activity: Default::default(),
            auto_key: Default::default(),
            clipboard: Mutex::new(Value::Null),
            white_autos: Default::default(),
            drafts: Default::default(),
            last_notes: Mutex::default(),
            commit: Default::default(),
            rights: Mutex::default(),
            with_cargo: std::sync::atomic::AtomicBool::new(true),
            at_hand: Default::default(),
            asks: Default::default(),
            may_review: Default::default(),
            recipes_told: RwLock::default(),
            plugs_told: RwLock::default(),
            may_connect: Default::default(),
            may_open: Default::default(),
            doors: Default::default(),
            mac: RwLock::new(Arc::new(permit::ThisMac)),
            heard_as: Default::default(),
            updates: Default::default(),
            control: Default::default(),
            hooks: Default::default(),
            returns: Default::default(),
            scripts: Default::default(),
            panels: Default::default(),
            chat: Default::default(),
            node: Default::default(),
            known: Default::default(),
            jobs_by: Default::default(),
            remote: RwLock::new(None),
            me: Default::default(),
            limits: RwLock::default(),
            session_limits: RwLock::default(),
            made: Mutex::default(),
            met: Mutex::default(),
            following: Mutex::default(),
            lit: Mutex::default(),
            nests: Mutex::default(),
            hears,
            replay: Default::default(),
            calibration: Default::default(),
        });
        let _ = app.me.set(Arc::downgrade(&app));
        // (a copy to look at follows nothing that goes on outside of it)
        if app.is_copy() {
            return app;
        }
        app.hook_up();
        app.panels_follow();
        // versions that come into the renders of a shot folder are placed by themselves (comp-io)
        let w = Arc::downgrade(&app);
        app.engine.watched.on_came(Arc::new(move |f: &std::path::Path| {
            if let Some(app) = w.upgrade() {
                tools::vfx::came(&app, f)
            }
        }));
        tools::photo_follow::hook_up(&app);
        // (those of the project that is open, and of every one that is opened)
        pn_engine::watched::follow_shots(&app.engine);
        app
    }
    /// Snapshot as seen by the current call (inside a batch: the draft so far; never another project than the one it began with).
    pub fn project(&self) -> ProjectRef {
        BATCH.with(|b| b.borrow().as_ref().map(|p| Arc::new(p.clone()))).unwrap_or_else(|| bound::project(&self.engine.doc))
    }
    /// The project, when one of its jobs takes the place of what lies there by itself. (Hardly ever: of a draft nothing is copied for all the others.)
    fn replacing(&self) -> Option<ProjectRef> {
        BATCH.with(|b| b.borrow().as_ref().map(|p| tools::render_replaces(p).then(|| Arc::new(p.clone())))).unwrap_or_else(|| Some(bound::project(&self.engine.doc)).filter(|p| tools::render_replaces(p)))
    }
    /// The project as it was when the current call began (inside a batch: the draft so far).
    pub(crate) fn begun(&self) -> ProjectRef {
        if BATCH.with(|b| b.borrow().is_some()) { self.project() } else { bound::begun().unwrap_or_else(|| self.project()) }
    }
    pub fn seq(&self, a: &Args) -> Result<SequenceRef> {
        let p = self.project();
        let id = self.seq_id(a)?;
        p.seq(id).cloned().with_context(|| format!("no timeline:{id}. Timelines: {}", timelines(&p)))
    }
    /// The timeline that the call names (`timeline`, by its id or its name), or the active one, without reading it or any other (`timelines`).
    pub fn seq_id(&self, a: &Args) -> Result<Id> {
        let p = self.project();
        match a.get("timeline").or(a.get("seq")) {
            None | Some(Value::Null) if MEANT.get() != 0 && p.sequences.contains_key(&MEANT.get()) => Ok(MEANT.get()),
            None | Some(Value::Null) => Some(p.active_sequence).filter(|i| *i != 0 && p.sequences.contains_key(i)).context("no active timeline; create one with timeline(op=create)"),
            Some(Value::String(s)) if parse_id(s).is_none() => {
                // (names, rates and lengths at a glance)
                let frames = |g: &pn_model::timelines::Glance| if g.duration.0 <= 0 { 0 } else { g.rate.to_frame(g.duration - Time(1)) + 1 };
                let all = p.sequences.glances().map(|g| (g.id, g.name.clone(), format!("{} fps, {} frames", g.rate, frames(&g))));
                let id = reasons::called("timeline", s, all)?;
                id.filter(|id| p.sequences.contains_key(id)).with_context(|| format!("no timeline named '{s}'. Timelines: {}", timelines(&p)))
            }
            Some(v) => {
                let id = id_of(v).context("timeline must be an id like timeline:3")?;
                Some(id).filter(|id| p.sequences.contains_key(id)).with_context(|| format!("no timeline:{id}. Timelines: {}", timelines(&p)))
            }
        }
    }
    /// The call is only rehearsed: what is no edit of the document does not happen either.
    pub(crate) fn rehearsing(&self, a: &Args) -> bool {
        DRY.get() || a.bool("dry_run") == Some(true)
    }
    /// An edit of what is read before it, which may take a while: `f` reads the film, makes what is to be put into it, and edits; where the film is another one by then in what it was made of
    /// (`Quicker`), all of it is done again, of the film as it is now. So nothing is lost that somebody else did meanwhile.
    pub(crate) fn of_what_is<R>(&self, f: impl Fn() -> Result<R>) -> Result<R> {
        for _ in 0..20 {
            match f() {
                Err(e) if e.is::<Quicker>() => {}
                r => return r,
            }
        }
        bail!("the history changed meanwhile: others change the same things all the time. Nothing was changed, try again")
    }
    /// One undoable edit honoring dry_run / expect_rev / label and batches. Returns (result, info json with rev + diff).
    pub fn mutate<R>(&self, a: &Args, label: &str, f: impl FnOnce(&mut Project) -> Result<R>) -> Result<(R, Value)> {
        self.mutate_key(a, label, "", f)
    }
    /// Jobs come into the render queue by `f`, which is no edit of what is made: no step, so that undo takes back the last edit and the jobs stay (`Document::queue_in`).
    /// Rehearsed, or among the calls of a batch, it is as `mutate`.
    pub fn enqueue<R>(&self, a: &Args, label: &str, f: impl FnOnce(&mut Project) -> Result<R>) -> Result<(R, Value)> {
        if a.bool("dry_run") == Some(true) || BATCH.with(|b| b.borrow().is_some()) {
            return self.mutate(a, label, f);
        }
        let mut info = json!({});
        let queued = self.engine.doc.queue_in(bound::opened(), expected(a), |p| {
            let before = p.clone();
            let r = f(p)?;
            pn_model::queue::settle(p);
            check(&before, p)?;
            self.together.respected(&before, p, false)?;
            info["diff"] = diff::project(&before, p);
            Ok(r)
        });
        let (r, rev) = queued.map_err(bound::told)?;
        info["rev"] = json!(rev);
        Ok((r, info))
    }
    pub fn mutate_key<R>(&self, a: &Args, label: &str, key: &str, f: impl FnOnce(&mut Project) -> Result<R>) -> Result<(R, Value)> {
        let since = std::time::Instant::now();
        let doc = &self.engine.doc;
        let (expect, force) = (expected(a), nested::forced(a));
        let label = a.label(label).to_string();
        let dry = a.bool("dry_run") == Some(true);
        if let Some(before) = BATCH.with(|b| b.borrow().clone()) {
            // the parts of a rehearsal see each other on its draft; on the draft of a real batch a rehearsed step leaves nothing
            let dry = dry && !(a.within_rehearsal && REHEARSED.get());
            unchanged_since(expect, doc.revision())?;
            let mut draft = before.clone();
            let (r, followed) = pn_model::edit::following(|| ripple::scoped(a, &mut draft, f));
            let (r, rip) = r?;
            if !dry && pn_model::actor() != "person" {
                tools::openfx::answered(self, &before, &mut draft)?
            }
            pn_model::edit::spread_photos(&before, &mut draft);
            let parted = shared::spread(&before, &mut draft)?;
            tools::mixer::linked(&before, &mut draft);
            tools::color::settle(&mut draft);
            pn_model::queue::settle(&mut draft);
            check(&before, &draft)?;
            self.together.respected(&before, &draft, dry)?;
            // what is stored is looked at there (`Document`); a draft and a dry run say the same
            in_range(&before, &draft)?;
            // the difference of the whole is what its caller reports
            let mut info = if dry { json!({"dry_run": true, "diff": diff::project(&before, &draft)}) } else { json!({}) };
            if dry {
                cost::tell(&mut info, &before, &draft, since);
            }
            ripple::tell(a, &mut info, &rip, &before, &draft);
            size::tell(&mut info, &followed);
            shared::parted(&mut info, &before, &draft, &parted);
            covers::tell(&mut info, &before, &draft);
            keyed::tell(a, force, &before, &draft)?;
            windows::left_behind(&before, &draft).into_iter().chain(windows::held(&before, &draft)).chain(windows::fades(&before, &draft)).chain(windows::shortened(&before, &draft)).chain(tools::color::another_space(&before, &draft)).chain(unheard::told(&before, &draft)).for_each(value::warn);
            if !dry {
                BATCH.with(|b| *b.borrow_mut() = Some(draft));
            }
            return Ok((r, info));
        }
        if dry {
            bound::still_here(doc)?;
            let (before, rev) = doc.now();
            unchanged_since(expect, rev)?;
            let mut draft = doc.draft_of(&before);
            let (r, followed) = pn_model::edit::following(|| ripple::scoped(a, &mut draft, f));
            let (r, rip) = r?;
            pn_model::edit::spread_photos(&before, &mut draft);
            let parted = shared::spread(&before, &mut draft)?;
            tools::mixer::linked(&before, &mut draft);
            tools::color::settle(&mut draft);
            pn_model::queue::settle(&mut draft);
            check(&before, &draft)?;
            self.together.respected(&before, &draft, true)?;
            // what is stored is looked at there (`Document`); a draft and a dry run say the same
            in_range(&before, &draft)?;
            let mut info = json!({"dry_run": true, "rev": rev, "diff": diff::project(&before, &draft)});
            cost::tell(&mut info, &before, &draft, since);
            ripple::tell(a, &mut info, &rip, &before, &draft);
            size::tell(&mut info, &followed);
            nested::tell(a, force, &mut info, &before, &draft)?;
            keyed::tell(a, force, &before, &draft)?;
            shared::tell(a, &mut info, &before, &draft);
            shared::parted(&mut info, &before, &draft, &parted);
            covers::tell(&mut info, &before, &draft);
            self.tell_nested(&mut info, &before, &draft);
            follows::of(&before, &draft).told(self);
            windows::left_behind(&before, &draft).into_iter().chain(windows::held(&before, &draft)).chain(windows::fades(&before, &draft)).chain(windows::shortened(&before, &draft)).chain(tools::color::another_space(&before, &draft)).chain(unheard::told(&before, &draft)).chain(ducking::lost(&before, &draft)).for_each(value::warn);
            return Ok((r, info));
        }
        // only a person's own repeated keys join into one step; every command of an agent or a script is a step of its own (one that comes in parts is one step all the same)
        let key = if pn_model::actor() == "person" || key.starts_with(tools::IN_PARTS) { key } else { "" };
        let mut info = json!({});
        let mut follow = None;
        // what plug-ins set in answer to an edit is part of it: of an agent's at once, outside of the lock of the history, of a person's right behind it
        let person = pn_model::actor() == "person";
        let asks = !person && tools::openfx::asks(&doc.snapshot());
        let mut was = None;
        let change = |p: &mut Project| -> Result<R> {
            let before = p.clone();
            let (r, followed) = pn_model::edit::following(|| ripple::scoped(a, p, f));
            let (r, rip) = r?;
            if asks {
                tools::openfx::answered(self, &before, p)?
            }
            was = (person && pn_model::plugins::any_openfx()).then(|| before.clone());
            pn_model::edit::spread_photos(&before, p);
            let parted = shared::spread(&before, p)?;
            tools::mixer::linked(&before, p);
            tools::color::settle(p);
            pn_model::queue::settle(p);
            check(&before, p)?;
            self.together.respected(&before, p, false)?;
            info["diff"] = diff::project(&before, p);
            ripple::tell(a, &mut info, &rip, &before, p);
            size::tell(&mut info, &followed);
            nested::tell(a, force, &mut info, &before, p)?;
            keyed::tell(a, force, &before, p)?;
            shared::tell(a, &mut info, &before, p);
            shared::parted(&mut info, &before, p, &parted);
            covers::tell(&mut info, &before, p);
            self.tell_nested(&mut info, &before, p);
            follow = Some(follows::of(&before, p));
            windows::left_behind(&before, p).into_iter().chain(windows::held(&before, p)).chain(windows::fades(&before, p)).chain(windows::shortened(&before, p)).chain(tools::color::another_space(&before, p)).chain(unheard::told(&before, p)).chain(ducking::lost(&before, p)).for_each(value::warn);
            Ok(r)
        };
        // light that is stored with clips (fx op=measure) is measured of what the edit makes of them, outside of the lock of the history: one step, one revision
        let edited = tools::openfx::editing(|| match asks || tools::found::stored(self) {
            false => doc.edit_in(bound::opened(), expect, &label, key, change),
            true => {
                bound::still_here(doc)?;
                let _open = self.drafts.open();
                let (base, rev) = doc.now();
                unchanged_since(expect, rev)?;
                let mut draft = doc.draft_of(&base);
                let r = change(&mut draft)?;
                // what a person did is seen at once, the number follows into the same step
                let follows = pn_model::actor() == "person" && doc.gesture_base().is_none() && tools::found::changed(&draft);
                if pn_model::actor() != "person" {
                    tools::found::of_draft(&self.engine, &mut draft, None)
                }
                let at_once = if follows { tools::found::shown_at_once(self, &label, &base, draft.clone())? } else { None };
                match at_once {
                    Some(rev) => Ok((r, rev)),
                    None => doc.edit_in(bound::opened(), expect, &label, key, |p| {
                        ensure!(tools::found::same(p, &base), "the project was changed by someone else while the light of its clips was measured; nothing was applied: do it again");
                        *p = draft;
                        Ok(r)
                    }),
                }
            }
        });
        let (r, rev) = edited.map_err(bound::told)?;
        if let Some(f) = follow {
            f.told(self)
        }
        if let Some(b) = was {
            tools::openfx::followed(self, &b, &doc.snapshot())
        }
        self.raw_in_films();
        info["rev"] = json!(rev);
        Ok((r, info))
    }
    /// Camera RAW that an edit brought into a film begins as its camera showed it. (Asked when an edit is over, also one that was dragged.)
    pub fn raw_in_films(&self) {
        if !App::on_a_draft() && self.engine.doc.gesture_base().is_none() {
            let came = pn_model::edit::raw_came();
            if !came.is_empty() {
                tools::photos_in_films(self, &came)
            }
        }
    }
    /// Several operations as one undo entry on a draft; nothing is committed when one fails.
    pub fn batch<R>(&self, a: &Args, label: &str, f: impl FnOnce() -> Result<R>) -> Result<(R, Value)> {
        // (what the calls of it take of others is of the step that it becomes: `by_ai::made_with`, `copies`)
        pn_model::by_ai::on_a_draft(|| self.batched(a, label, f))
    }
    fn batched<R>(&self, a: &Args, label: &str, f: impl FnOnce() -> Result<R>) -> Result<(R, Value)> {
        let dry = DRY.get() || a.bool("dry_run") == Some(true);
        if let Some(before) = BATCH.with(|b| b.borrow().clone()) {
            // a rehearsal inside of a batch that is meant
            if dry && !REHEARSED.get() {
                REHEARSED.set(true);
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
                REHEARSED.set(false);
                let now = BATCH.with(|b| b.borrow_mut().replace(before.clone()));
                let d = now.map(|now| diff::project(&before, &now));
                return Ok((r.map_err(|_| anyhow!("internal error in batch"))??, json!({"dry_run": true, "diff": d})));
            }
            // inside a draft (a drag, a preview): all of it or nothing
            return match f() {
                Ok(r) => {
                    let d = BATCH.with(|b| b.borrow().as_ref().map(|now| diff::project(&before, now)));
                    Ok((r, json!({"diff": d})))
                }
                Err(e) => {
                    BATCH.with(|b| *b.borrow_mut() = Some(before));
                    Err(e)
                }
            };
        }
        let since = std::time::Instant::now();
        let (expect, force) = (expected(a), nested::forced(a));
        bound::still_here(&self.engine.doc)?;
        let _open = self.drafts.open();
        let (base, rev) = self.engine.doc.now();
        unchanged_since(expect, rev)?;
        BATCH.with(|b| *b.borrow_mut() = Some(self.engine.doc.draft_of(&base)));
        REHEARSED.set(dry);
        keyed::FORCED.set(force);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        keyed::FORCED.set(false);
        REHEARSED.set(false);
        let mut draft = BATCH.with(|b| b.borrow_mut().take()).unwrap();
        let r = r.map_err(|_| anyhow!("internal error in batch"))??;
        let person = pn_model::actor() == "person";
        if !dry && !person && tools::found::stored(self) {
            tools::found::of_draft(&self.engine, &mut draft, None)
        }
        let mut info = if dry { json!({"dry_run": true}) } else { json!({}) };
        // what it leaves of what others show counts at its end
        nested::tell(a, force, &mut info, &base, &draft)?;
        shared::tell(a, &mut info, &base, &draft);
        self.tell_nested(&mut info, &base, &draft);
        ducking::lost(&base, &draft).into_iter().for_each(value::warn);
        info["diff"] = diff::project(&base, &draft);
        let follow = follows::of(&base, &draft);
        if dry {
            cost::tell(&mut info, &base, &draft, since);
            follow.told(self);
            return Ok((r, info));
        }
        // what a person did is seen at once, the light of what it changed follows into the same step
        let follows = person && self.engine.doc.gesture_base().is_none() && tools::found::changed(&draft);
        let at_once = if follows { tools::openfx::editing(|| tools::found::shown_at_once(self, a.label(label), &base, draft.clone()))? } else { None };
        let rev = match at_once {
            Some(rev) => rev,
            None => {
                let ended = tools::openfx::editing(|| self.engine.doc.edit_in(bound::opened(), expect, a.label(label), "", |p| {
                    ensure!(tools::found::same(p, &base), "the project was changed by someone else while the batch ran; nothing was applied");
                    *p = draft.clone();
                    Ok(())
                }));
                ended.map_err(bound::told)?.1
            }
        };
        follow.told(self);
        if person {
            tools::openfx::followed(self, &base, &draft)
        }
        self.raw_in_films();
        info["rev"] = json!(rev);
        Ok((r, info))
    }
    /// Runs `f` on a draft of `base`; commands inside see and change the draft only.
    fn on_draft<R>(&self, base: &Project, f: impl FnOnce() -> Result<R>) -> Result<(R, Project)> {
        ensure!(BATCH.with(|b| b.borrow().is_none()), "a draft is already open");
        BATCH.with(|b| *b.borrow_mut() = Some(self.engine.doc.draft_of(base)));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        let draft = BATCH.with(|b| b.borrow_mut().take()).context("draft lost")?;
        Ok((r.map_err(|_| anyhow!("internal error in a command"))??, draft))
    }
    /// The call is part of a batch, a drag or a look at what would be.
    pub(crate) fn on_a_draft() -> bool {
        BATCH.with(|b| b.borrow().is_some())
    }
    /// The project as it would be after a command, without changing anything (hover previews, G-81).
    pub fn draft_call(&self, ctx: &Ctx, tool: &str, args: Value) -> Result<(Out, ProjectRef)> {
        let base = self.engine.doc.snapshot();
        let (o, p) = pn_model::by_ai::on_a_draft(|| self.on_draft(&base, || self.call(ctx, tool, args)))?;
        Ok((o, Arc::new(p)))
    }
    /// A command inside a drag: it runs on the state before the gesture and its result is shown at once; `doc.gesture_commit` makes it one
    /// undo step, `doc.gesture_cancel` takes it back. A failing command leaves the last good state in place.
    pub fn gesture_call(&self, ctx: &Ctx, tool: &str, args: Value) -> Result<Out> {
        pn_model::by_ai::on_a_draft(|| self.dragged(ctx, tool, args))
    }
    fn dragged(&self, ctx: &Ctx, tool: &str, args: Value) -> Result<Out> {
        let base = self.engine.doc.gesture_base().context("no gesture is open")?;
        let kept = tools::macros::recording().then(|| args.clone());
        // (what an agent drags in the window is the agent's, as its call is: the step is noted here, where the draft is put in)
        let agents = self.activity.behind(ctx.actor);
        let (o, p) = self.on_draft(&base, || self.call(ctx, tool, args))?;
        let was = self.engine.doc.snapshot();
        tools::openfx::editing(|| {
            pn_model::acting_as(ctx.actor, || {
                pn_model::by_ai::behind(&agents, || {
                    self.engine.doc.gesture(|x| {
                        *x = p;
                        Ok(())
                    })
                })
            })
        })?;
        if ctx.actor == "person" {
            tools::openfx::followed(self, &was, &self.engine.doc.snapshot())
        }
        if let Some(a) = kept {
            tools::macros::dragged(self, tool, a, &o.json);
        }
        Ok(o)
    }
    pub fn clipboard(&self) -> Value {
        self.clipboard.lock().clone()
    }
    /// What is on the clipboard ("clips", "nodes", "markers" …), without copying it.
    pub fn clipboard_kind(&self) -> Option<String> {
        let c = self.clipboard.lock();
        if c.is_null() { None } else { Some(c["pounce"].as_str().unwrap_or("other").to_string()) }
    }
    /// A dry run leaves the clipboard alone.
    pub fn set_clipboard(&self, v: Value) {
        if !DRY.get() {
            *self.clipboard.lock() = v
        }
    }
    pub fn playhead(&self, seq: &Sequence) -> Time {
        let s = self.engine.playback.state();
        if s.seq == seq.id || (s.seq == 0 && self.project().active_sequence == seq.id) { s.t } else { Time::ZERO }
    }
    pub fn selection(&self) -> Vec<Id> {
        self.ui.read().as_ref().map(|u| u.selection()).unwrap_or_default()
    }
    /// Run a tool by name with JSON arguments (already validated or not).
    pub fn call(&self, ctx: &Ctx, tool: &str, args: Value) -> Result<Out> {
        let outer = DEPTH.get() == 0;
        // whoever does the next thing does not wait for the number of the last one
        if outer && ctx.actor == "person" && BATCH.with(|b| b.borrow().is_none()) {
            self.light_followed(true)
        }
        if outer {
            drop(tools::color::forget())
        }
        let _apart = (outer && ctx.actor != "person").then(|| self.activity.apart());
        // what lies on the disk now is what this call is about (the window looks by itself, and never waits for a disk)
        // (an edit waits for a look at what it names alone; that at all the others goes on beside it, and its answer waits for that)
        let beside = (outer && ctx.actor != "person").then(|| match named_media::of(self, tool, &args) {
            Some(these) => self.engine.doc.refresh_beside(Looked::Glance, LOOK, these),
            None => {
                self.engine.doc.refresh_soon(Looked::Glance, LOOK);
                None
            }
        });
        // the process is not napped while a program's call is served (a call of the person is an event of the window, which needs nothing of this)
        let _working = (outer && ctx.actor != "person").then(sys::working);
        // a program that asks shows that the Mac is awake, whether or not the system said so, once the clocks have seen it sleep (or no sleep came): what stood
        // still for its sleep (renders, the work of agents that renders, and whatever waits for the wake) goes on before the call is done, and the answer says so.
        // Before, the call is served and sets nothing going: the system sleeps seconds after its word (the window: the person's hand)
        let sign = (outer && ctx.actor != "person").then(|| self.engine.sign_of_life("a program asked"));
        let woke = match sign {
            Some(pn_engine::asleep::Sign::Woke(d)) => Some(d).filter(|_| self.engine.exporter.list().iter().any(|j| j.live())),
            _ => None,
        };
        // from here on, also while somebody is asked whether it may
        // (what the assistant does is about the film in which the person spoke to it)
        let of = (outer && ctx.actor == chat::ACTOR).then(|| self.chat.enters(self, tool, &args)).transpose()?;
        let _project = outer.then(|| bound::enter(&self.engine.doc, of.as_ref().and_then(|o| o.1.clone())));
        let entered = bound::opened();
        // what names of colour spaces mean
        let _spaces = outer.then(|| pn_color::own::here(pn_engine::spaces::names(&self.engine.doc.snapshot(), ctx.actor != "person")));
        // (asked only where something is called as a plug-in is)
        let args = if outer && args_name_plug(&args) { tools::plug::full(args) } else { args };
        let plugs = (outer && args_name_plug(&args)).then(|| args.clone());
        // (programs of custom nodes that a call writes as it is given them are its caller's own)
        let wrote = (outer && find(tool).is_some_and(|t| !t.read_only)).then(|| (self.project(), args.clone()));
        let r = match of {
            None => self.call_inner(ctx, tool, args),
            Some((turn, _)) => {
                let (r, made) = pn_model::steps_made(|| self.call_inner(ctx, tool, args));
                self.chat.did(self, turn, made, r.is_ok() && bound::opened() != entered);
                r.map(chat::pictures_alone)
            }
        };
        if let Some(Some(b)) = beside {
            b.over()
        }
        if let (Some((before, a)), Ok(_)) = (&wrote, &r) {
            tools::comp_code::written(self, ctx, before, &self.project(), a)
        }
        // (who calls may be gone in a moment)
        if outer && ctx.actor != "person" {
            self.past.catch_up()
        }
        if outer {
            self.observe()
        }
        let r = r.map(|mut o| {
            if let (Some(a), Some(m)) = (&plugs, o.json.as_object_mut())
                && !find(tool).is_some_and(|t| t.read_only)
                && !m.contains_key("installed")
            {
                let said = tools::plug::told(a);
                if !said.is_empty() {
                    m.insert("plug_ins".into(), json!(said));
                }
            }
            o
        });
        // (what rests after this call, a render that it added too)
        let waits = sign.is_some() && self.engine.exporter.asleep() && self.engine.exporter.list().iter().any(|j| j.live());
        let r = r.map(|mut o| {
            let said = match woke {
                Some(d) => {
                    let long = if d.as_secs() < 90 { format!("{} s", d.as_secs()) } else { format!("{:.0} min", d.as_secs_f64() / 60.0) };
                    Some(format!("renders stood still for {long} because this Mac was said to sleep, and nothing said that it woke: they go on now"))
                }
                None if waits => Some("renders stand still because this Mac goes to sleep: they go on by themselves when it is awake again, or when the person at this Mac resumes them".into()),
                None => None,
            };
            if let (Some(said), Some(m)) = (said, o.json.as_object_mut()) {
                if let Value::Array(l) = m.entry("warnings").or_insert_with(|| json!([])) {
                    l.push(said.into())
                }
            }
            o
        });
        // unsaved work that cannot be kept: said once, to whoever asks next (the window has words of its own)
        let r = r.map(|mut o| {
            if let Some(m) = o.json.as_object_mut().filter(|_| outer && ctx.actor != "person")
                && let Some(why) = self.engine.doc.unkept_news()
            {
                m.insert("unkept".into(), json!(format!("unsaved changes cannot be kept in case of a crash: {why}. project(op=save) writes them into the file")));
            }
            o
        });
        // older steps of the history that cannot be put on the disk, or be read back
        let r = r.map(|mut o| {
            if let Some(m) = o.json.as_object_mut().filter(|_| outer && ctx.actor != "person")
                && let Some(n) = self.engine.doc.undo_news()
            {
                m.insert("undo_history".into(), json!(n.to_string()));
            }
            o
        });
        // and once, with the next answer, that a recording was replaced
        let r = r.map(|mut o| {
            if let Some(m) = o.json.as_object_mut().filter(|_| outer && ctx.actor != "person") {
                let news = self.engine.doc.replaced_news(true);
                if !news.is_empty() && !m.contains_key("replaced_media") {
                    m.insert("replaced_media".into(), json!(tools::media::replaced(&news)));
                }
            }
            o
        });
        // and that a LUT was changed
        let r = r.map(|mut o| {
            if let Some(m) = o.json.as_object_mut().filter(|_| outer && ctx.actor != "person") {
                let news = self.engine.luts.news(&self.engine.doc);
                if !news.is_empty() {
                    let l: Vec<Value> = news.iter().map(|f| json!({"path": f, "changed": "it holds something else now than when it was chosen; what uses it is shown with what it holds now"})).collect();
                    m.insert("replaced_luts".into(), json!(l));
                }
                // or went away
                let gone = self.engine.luts.gone();
                if !gone.is_empty() {
                    m.insert("missing_luts".into(), json!(gone.iter().map(|(f, what)| json!({"path": f, "what": what})).collect::<Vec<_>>()));
                }
            }
            o
        });
        // who lost the project hears of it at once, whatever the call was (the window has words of its own)
        match taken_away(&self.engine.doc).filter(|_| outer && ctx.actor != "person") {
            None => r,
            Some(w) => match r {
                Ok(mut o) => {
                    if let Some(m) = o.json.as_object_mut() {
                        m.insert("lock_lost".into(), json!(w));
                    }
                    Ok(o)
                }
                Err(e) if format!("{e:#}").contains(&w) => Err(e),
                Err(e) => Err(anyhow!("{e:#} (besides: {w})")),
            },
        }
    }
    fn call_inner(&self, ctx: &Ctx, tool: &str, args: Value) -> Result<Out> {
        if ctx.actor == "person" {
            return self.called(ctx, tool, args);
        }
        // (what others call it)
        let (tool, args, told) = match otherwise::read(self, tool, &args) {
            Some((t, v)) => {
                let told = (t != tool || v["op"] != args["op"]).then(|| otherwise::told(&t, &v));
                (std::borrow::Cow::Owned(t), v, told)
            }
            None => (std::borrow::Cow::Borrowed(tool), args, None),
        };
        let told: Vec<String> = told.into_iter().chain(otherwise::measures(&tool, &args)).collect();
        let r = self.called(ctx, &tool, args);
        r.map(|mut o| {
            if let Some(m) = o.json.as_object_mut().filter(|_| !told.is_empty()) {
                match m.entry("warnings").or_insert_with(|| json!([])) {
                    Value::Array(l) => l.extend(told.into_iter().map(Value::from)),
                    _ => {}
                }
            }
            o
        })
    }
    fn called(&self, ctx: &Ctx, tool: &str, args: Value) -> Result<Out> {
        let t = find(tool).with_context(|| {
            let near = nearest(tool, tools::all().iter().map(|t| t.name));
            format!("unknown tool '{tool}'. Did you mean {}? Use schema_get(kind=tools) for the full list.", near.join(", "))
        })?;
        let args = if args.is_null() { json!({}) } else { args };
        // (what this version holds back is refused by its name, and nothing that is said of anything else tells of it)
        doors::in_this_version(t.name, &args)?;
        let t = tools::there().find(|x| x.name == t.name).unwrap_or(t);
        let asks = ctx.actor.starts_with("agent:") || ctx.actor == "cli";
        let mut a = match validate(t, args.clone(), ctx.actor) {
            Ok(v) => Args::new(v)?,
            // an argument that the operation does not take is not asked for in another form first
            Err(e) if asks => return Err(uses::stray(t, &args).err().unwrap_or(e)),
            Err(e) => return Err(e),
        };
        // (before anybody is asked about it)
        doors::in_this_version(t.name, a.raw())?;
        chat::admits(ctx.actor, t.name, a.raw())?;
        // whoever calls, and everybody who has set up what calls
        if DEPTH.get() == 0 && ctx.actor.strip_prefix("agent:").is_some_and(|c| c.starts_with(remote::PREFIX)) {
            remote::know(self, &ctx.actor[6..]);
        }
        let behind: Vec<String> = self.activity.behind(ctx.actor).into_iter().map(|w| format!("agent:{w}")).collect();
        std::iter::once(ctx.actor).chain(behind.iter().map(String::as_str)).try_for_each(|who| scopes::admit(self, t, &a, who))?;
        there::admit(self, t, &a, ctx.actor)?;
        replay::admit(self, t, &a)?;
        let dry = DRY.get() || a.bool("dry_run") == Some(true);
        if !dry {
            rolling::admit(self, ctx, t.name, a.raw())?
        }
        // (the window may send more than an operation needs)
        if ctx.actor.starts_with("agent:") || ctx.actor == "cli" {
            uses::check(t, &a)?
        }
        // it is about the project that is open
        let mut about = false;
        if !t.read_only {
            if dry {
                a.rehearse()
            }
            if a.bool("rebase") != Some(true) {
                unchanged_since(expected(&a), self.engine.doc.revision())?;
            }
            if !matches!((t.name, a.op()), ("project", _)) {
                if let Some(w) = expected(&a).and_then(|_| taken_away(&self.engine.doc)) {
                    bail!("{w}. expect_rev means a project that is this session's; nothing was changed")
                }
                unchanged_on_disk(&self.engine.doc, expected(&a))?;
            }
            let what = if a.op().is_empty() { t.name.to_string() } else { format!("{} op={}", t.name, a.op()) };
            let (rehearsable, undoable) = reach(t.name, &a);
            about = rehearsable || matches!(t.name, "project" | "history");
            ensure!(undoable || BATCH.with(|b| b.borrow().is_none()), "{what} cannot run inside a batch: it could not be taken back with the rest");
            pn_model::acting_as(ctx.actor, || files::admit(self, t, &a))?;
            if dry && !rehearsable {
                return Ok(rehearse::told(self, t, &a).into());
            }
        }
        let _p = perf::scope("command");
        struct Scope(bool, bool, &'static str);
        impl Drop for Scope {
            fn drop(&mut self) {
                DEPTH.set(DEPTH.get() - 1);
                DRY.set(self.0);
                OVER_LOCKS.set(self.1);
                TOOL.set(self.2)
            }
        }
        // what runs inside of an agent's call needs the same word as it would alone
        let inner = DEPTH.get() > 0 && !dry && !t.read_only && ctx.actor.starts_with("agent:");
        let needs = if inner { self.activity.within(self, ctx.actor, t.name, a.raw())? } else { Default::default() };
        let outer = DEPTH.replace(DEPTH.get() + 1) == 0;
        let _d = Scope(DRY.replace(dry), OVER_LOCKS.replace(matches!((t.name, a.op()), ("project", "restore") | ("project_settings", _) | ("track", _) | ("interchange", _) | ("lut", "relink"))), TOOL.replace(t.name));
        // (photos that came in a moment ago are seen and written as they begin)
        if outer && !dry && ctx.actor != "person" && tools::photos_begun(self, ctx, t.name, &a) {
            bound::waited(&self.engine.doc)
        }
        // long work is a line of the list of background work. What a person waits for (pressed in the window) goes on at once, without rests, also when the
        // Mac is warm: only what is played or recorded holds it, so that nothing of that drops. Work of agents and work behind what is shown (`nobody_waits`)
        // goes at the pace of such work (pn_engine::background, its first lines)
        let waited = ctx.actor == "person" && WAITED.get();
        let task = (outer && !dry && t.slow_with(a.raw())).then(|| self.engine.background.begin(pace::Class::Analysis, t.title, ctx.actor == "person"));
        let progress = |f: f64, note: &str| {
            if let Some(k) = &task {
                k.progress(f as f32, note)
            }
            (ctx.progress)(f, note)
        };
        // a copy of a camera card waits for nobody; one that is in the list of background work can be paused there
        let (paced, listed) = (t.name != "media_ingest", ctx.actor != "person");
        let cancelled = || match &task {
            Some(k) if !paced => (ctx.cancelled)() || k.cancelled() || (listed && !k.unless_paused(ctx.cancelled)),
            Some(k) => (ctx.cancelled)() || k.cancelled() || !if waited { k.while_played(ctx.cancelled) } else { k.go_on(ctx.cancelled) },
            None => (ctx.cancelled)(),
        };
        let own = Ctx { progress: &progress, cancelled: &cancelled, actor: ctx.actor };
        let run = || self.activity.for_all(self, ctx, t, &a, || {
            // another one may have been opened while somebody was asked
            if about {
                bound::still_here(&self.engine.doc)?
            }
            // and whoever asked for it may be gone
            if !t.read_only {
                life::check()?
            }
            // the person was asked about a plug-in by its name: that is their review of it
            if !t.read_only && args_name_plug(a.raw()) {
                let client = ctx.actor.strip_prefix("agent:").or((ctx.actor == "cli").then_some("cli"));
                if let Some(client) = client {
                    tools::plug::agreed(self, client, t.name, a.raw())
                }
            }
            let fence = scopes::fences(self, std::iter::once(ctx.actor).chain(behind.iter().map(String::as_str)));
            // (what an agent caused is the agent's, also by the window or a macro that it set up: I-11)
            let agents_behind: Vec<String> = behind.iter().filter_map(|w| w.strip_prefix("agent:")).map(str::to_string).collect();
            let was = jobs_of(t).then(|| self.replacing());
            // and its files go where whoever asks for it may put some (`ground`)
            // (what is undone with a step writes none)
            let hand = if t.read_only || App::on_a_draft() { ground::now() } else { files::hand(self, ctx.actor, !behind.is_empty()) };
            let r = pn_model::fence::within(fence, || pn_model::acting_as(ctx.actor, || ground::by(hand, || ground::of_agent(if ctx.actor.starts_with("agent:") || !behind.is_empty() { self.session } else { 0 }, || pn_model::by_ai::behind(&agents_behind, || pn_model::by_ai::with(by_network::of(t.name, &a), || {
                // (what it makes of files of the library that it names is also of the agents who made them: `makers`)
                // (and what is kept in the library is also of those who made what it is made of)
                if !t.read_only {
                    makers::named_in(t.name, a.raw());
                    makers::kept_of(self, t.name, a.raw())
                }
                // (what macOS keeps from Pounce is asked for)
                if !dry {
                    permit::files(self, &own, files::reached(t.name, a.op(), a.raw()))?
                }
                (t.run)(self, &own, &a)
            }))))));
            if let (Some(was), Ok(_), Some(now)) = (&was, &r, was.is_some().then(|| self.replacing()).flatten()) {
                tools::render_written(self, ctx, (t.name, &a), was.as_deref(), &now)
            }
            if let Some(k) = &task {
                k.finish(r.as_ref().map(drop).map_err(|e| format!("{e:#}")))
            }
            r
        });
        if outer && ctx.actor != "person" {
            pn_render::luts::LutStore::global().look_again()
        }
        if outer {
            value::take_clamped();
            value::take_read();
            value::take_warnings();
            pn_model::kept_undone();
            pn_base::output::not_kept();
            #[cfg(test)]
            args::READ.take();
        }
        // who types on the command line is asked nothing: what a call replaces or takes is said when it is done (not of what was made by the same session)
        let own = |n: &rights::Need| n.0 == rights::Right::Replace && matches!(&n.1.what, rights::What::File(f) if files::made_here(self, f));
        let taken = if outer && ctx.actor == "cli" && !t.read_only && !dry { rights::needed(self, t.name, a.raw()).into_iter().filter(|n| n.0 != rights::Right::Place && !n.1.is_name() && !own(n)).collect() } else { vec![] };
        let had = (outer && !t.read_only && !dry && !(t.name == "media_relink" && ctx.actor == "person")).then(|| (self.project(), std::time::SystemTime::now()));
        let mut out = if outer && ctx.actor.starts_with("agent:") { self.activity.run(self, ctx, t, &a, run) } else { rights::granting(&needs.0, run) }.map_err(|e| say_unlock(e, t, a.op()))?;
        // (that a film has something read again does not say that it is the file that it was made with: `carry::here`)
        if let Some((had, began)) = had {
            let now = self.project();
            pn_engine::carry::here::taught(&had, &now);
            if !Arc::ptr_eq(&had, &now) {
                let files: Vec<_> = files::mentioned(t.name, a.raw()).iter().map(|f| abs_path(f)).filter(|f| f.exists()).collect();
                // (a still is the one thing that a call makes and a film knows by its place; nothing is looked through for any other)
                if !files.is_empty() || t.name == "still" {
                    pn_engine::carry::here::called(&had, &now, &files, began)
                }
                match t.name {
                    "media_proxy" | "media_set" | "param_set" => pn_engine::carry::here::proxies(&had, &now, &files),
                    "media_import" => pn_engine::carry::here::imported(&had, &now, &files),
                    // (what lies outside of the folder of a timeline of another program, that only names it)
                    "interchange" if a.op() == "import" => {
                        let far = pn_engine::carry::here::by_document(&had, &now, &files);
                        if let (false, Some(o)) = (far.is_empty(), out.json.as_object_mut()) {
                            o.insert("stay".into(), json!({"files": far.len(), "first": far.iter().take(5).collect::<Vec<_>>(), "note": "they lie outside of the folder of the document, which only names them: they are in the timeline, and stay on this Mac when the project is archived or packed until the person at it lets them go along (in the window: File > Files That Stay Behind)"}));
                        }
                    }
                    _ => {}
                }
            }
        }
        self.activity.done(self, ctx.actor, (t.name, a.raw()), needs, &mut out.json);
        // (what is typed on the command line is asked about by nobody: what it replaced or took is said)
        rights::tell(self, ctx.actor, (t.name, a.raw()), &taken, rights::TYPED, &mut out.json);
        // (steps that were undone, of others, which this call dropped: where they are kept)
        if outer {
            undone::told(self, &mut out.json)
        }
        // nothing is brought into its range without a word
        let clamped = if outer { value::take_clamped() } else { vec![] };
        let read = if outer { value::take_read() } else { vec![] };
        if let (false, Some(o)) = (read.is_empty(), out.json.as_object_mut()) {
            o.insert("read_as".into(), json!(read));
        }
        let left = if outer { pn_base::output::not_kept() } else { vec![] };
        // (what Pounce keeps for itself is no news; hardly ever is there anything)
        if !left.is_empty() {
            let home = support_dir().to_string_lossy().into_owned();
            left.into_iter().filter(|w| !w.starts_with(&home)).for_each(value::warn)
        }
        let news = if outer { self.together.take_news(ctx.actor) } else { vec![] };
        for w in news.into_iter().chain(if outer { value::take_warnings() } else { vec![] }) {
            if out.json.is_object() {
                warn(&mut out.json, Some(w))
            }
        }
        if let (false, Some(o)) = (clamped.is_empty(), out.json.as_object_mut()) {
            o.insert("clamped".into(), json!(clamped));
        }
        if outer {
            short_numbers(&mut out.json);
            tools::macros::ran(self, ctx.actor, t, &a, &out.json);
            // frame_get means its pictures
            if let Some(n) = a.i64("max_tokens").filter(|_| t.read_only && t.name != "frame_get") {
                budget::apply(&mut out.json, n)
            }
        }
        Ok(out)
    }
    /// Ask for permission ahead of a call of an agent (see `activity`). Ok when the call may run, or is wrong in a way that `call` explains.
    pub fn admit(&self, ctx: &Ctx, tool: &str, args: &Value) -> Result<()> {
        let Some(t) = find(tool).filter(|_| ctx.actor.starts_with("agent:")) else { return Ok(()) };
        let args = if args.is_null() { json!({}) } else { args.clone() };
        match validate(t, args, ctx.actor).and_then(Args::new) {
            // (what this version does not have, and what would end a recording, is said by the call)
            Ok(a) if doors::in_this_version(t.name, a.raw()).is_err() || rolling::admit(self, ctx, t.name, a.raw()).is_err() => Ok(()),
            Ok(a) => self.activity.admit(self, ctx, t, &a),
            Err(_) => Ok(()),
        }
    }
    pub fn note(&self, s: String) {
        let mut n = self.last_notes.lock();
        n.push(s);
        let l = n.len();
        if l > 200 {
            n.drain(..l - 200);
        }
    }
}
/// A command that could make or change a job of the queue by what whoever calls it says. (Those that consist of others are told by these; what comes with a file is nobody's
/// word here.)
fn jobs_of(t: &ToolDef) -> bool {
    !t.read_only && !matches!(t.name, "batch" | "macro" | "command_run" | "recipe" | "script" | "project" | "project_manager" | "project_package" | "project_template" | "interchange" | "collab" | "shared_bin" | "snapshot" | "timeline_backup" | "diff")
}
/// What an edit may leave behind: a sound project, and locked tracks as they were.
/// Numbers of single precision are written with the digits they have: 0.6, not 0.6000000238418579.
fn short_numbers(v: &mut Value) {
    match v {
        Value::Array(l) => l.iter_mut().for_each(short_numbers),
        Value::Object(m) => m.values_mut().for_each(short_numbers),
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap_or(0.0);
            let single = x as f32;
            if single as f64 == x && let Ok(short) = single.to_string().parse::<f64>() && let Some(n) = serde_json::Number::from_f64(short) {
                *v = Value::Number(n)
            }
        }
        _ => {}
    }
}
fn timelines(p: &Project) -> String {
    p.sequences.glances().map(|q| format!("{} (timeline:{})", q.name, q.id)).collect::<Vec<_>>().join(", ")
}
fn place_call(t: &str) -> String {
    format!("track(op=set, track={t}, values={{\"position_lock\":false}})")
}
/// The model says that a track is locked; a command says which call unlocks it, and which does without.
fn say_unlock(e: AnyError, t: &ToolDef, op: &str) -> AnyError {
    let s = format!("{e:#}");
    let call = |t: &str| format!("track(op=set, track={t}, values={{\"locked\":false}})");
    if let Some((head, rest)) = s.split_once("is locked: unlock it to edit it") {
        let track = head.rsplit_once("track ").map(|x| x.1.trim()).filter(|t| args::is_track_label(t)).unwrap_or("V1");
        return anyhow!("{head}is locked: unlock it with {}{rest}", call(track));
    }
    // clips that stay where they are
    if let Some((head, rest)) = s.split_once("are locked in place: unlock their places to edit them") {
        let track = head.rsplit_once("track ").map(|x| x.1.trim()).filter(|t| args::is_track_label(t));
        return match track {
            Some(t) => anyhow!("{head}are locked in place: {} opens them{rest}; nothing was changed", place_call(t)),
            None => anyhow!("{head}are locked in place: param_set(target=\"timeline:<id>\", values={{\"position_lock\":false}}) opens them{rest}; nothing was changed"),
        };
    }
    if let Some((head, rest)) = s.split_once("are locked in place: unlock their places, or unlink the clips") {
        let track = head.trim_end().strip_suffix(", whose clips").and_then(|h| h.rsplit_once(' ')).map(|x| x.1).filter(|t| args::is_track_label(t)).unwrap_or("V1");
        let alone = if uses::takes(t.name, op, "linked") && t.has("linked") { "; linked=false leaves what lies there as it is" } else { "" };
        return anyhow!("{head}are locked in place: open them with {}, or unlink the clips{alone}{rest}; nothing was changed", place_call(track));
    }
    // a partner of the clip lies on a locked track
    if let Some((head, (track, rest))) = s.split_once("is locked: unlock ").and_then(|x| Some((x.0, x.1.split_once(", or unlink the clips")?))).filter(|x| args::is_track_label(x.1.0)) {
        let alone = if uses::takes(t.name, op, "linked") && t.has("linked") { "; linked=false leaves what lies on it as it is" } else { "" };
        return anyhow!("{head}is locked: unlock {track} with {}, or unlink the clips{alone}{rest}; nothing was changed", call(track));
    }
    // what is placed does not go past a locked track
    match s.split_once(" track: unlock ").and_then(|x| Some((x.0, x.1.split_once(", target another one, or name the track")?))) {
        Some((head, (track, _))) if args::is_track_label(track) => {
            let name = if t.has("audio_track") && head.ends_with("audio") { "name another one (audio_track)" } else if t.has("track") { "name another one (track)" } else { "name another one" };
            let call = if head.contains("locked in place") { place_call(track) } else { call(track) };
            anyhow!("{head} track: {name}, or unlock it with {call}; nothing was changed")
        }
        _ => e,
    }
}
fn check(before: &Project, after: &Project) -> Result<()> {
    if !OVER_LOCKS.get() {
        locked_untouched(before, after)?
    }
    let e = pn_model::validate::validate_edit(before, after);
    ensure!(e.is_empty(), "the edit would corrupt the project ({}); nothing was changed", e.join("; "));
    tools::openfx::pictured(before, after)?;
    pn_model::fence::check(before, after)
}
fn locked_untouched(before: &Project, after: &Project) -> Result<()> {
    // who a clip is linked with is the business of the other clips too
    let same = |a: &Clip, b: &Clip| a == b || Clip { link: 0, ..a.clone() } == Clip { link: 0, ..b.clone() };
    // (of those that both have: one that went is not read for it)
    for ((_, s), now) in before.sequences.differ(&after.sequences) {
        if Arc::ptr_eq(now, s) {
            continue;
        }
        for t in s.tracks().filter(|t| t.locked) {
            let Some(n) = now.track(t.id).filter(|n| n.locked) else { continue };
            let kept = Arc::ptr_eq(n, t) || n.clips.len() == t.clips.len() && n.clips.iter().zip(&t.clips).all(|(x, y)| Arc::ptr_eq(x, y) || same(x, y));
            ensure!(kept, "track {} is locked: unlock it to edit it", s.track_label(t.id));
        }
        pn_model::edit::kept_places(s, now).map_err(|e| anyhow!("{e}"))?;
    }
    Ok(())
}
/// Adds to the warnings of a result.
fn warn(info: &mut Value, w: Option<String>) {
    if let Some(w) = w {
        match info["warnings"].as_array_mut() {
            Some(l) => l.push(json!(w)),
            None => info["warnings"] = json!([w]),
        }
    }
}
pub(crate) fn expected(a: &Args) -> Option<u64> {
    a.i64("expect_rev").map(|r| u64::try_from(r).unwrap_or(u64::MAX))
}
/// Somebody else has changed in the meantime what an edit was made of (`App::of_what_is`).
#[derive(Debug)]
pub(crate) struct Quicker;
impl std::fmt::Display for Quicker {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("somebody else was quicker")
    }
}
impl std::error::Error for Quicker {}
/// What an edit was made of is as it was read.
pub(crate) fn as_read(same: bool) -> Result<()> {
    if same { Ok(()) } else { Err(Quicker.into()) }
}
/// Revisions count the changes of this process; a file that another one wrote makes them stale as well.
fn unchanged_on_disk(doc: &Document, expect: Option<u64>) -> Result<()> {
    if let Some(w) = expect.and_then(|_| doc.changed_on_disk()) {
        bail!("project changed: {w}, after it was read here. expect_rev means the state of this process: read the file again with project(op=open), or keep what is here with project(op=save_as)")
    }
    Ok(())
}
fn taken_away(doc: &Document) -> Option<String> {
    let h = doc.lock_lost()?;
    Some(format!("the project was taken over by {h}: it cannot be saved here any more. project(op=save_as) keeps what is here under another name, project(op=open) reads the file again, project(op=take_over) takes it back"))
}
fn unchanged_since(expect: Option<u64>, rev: u64) -> Result<()> {
    let Some(e) = expect.filter(|e| *e != rev) else { return Ok(()) };
    bail!("project changed: expected revision {e} but it is {rev}. Re-read the state (timeline_get / project_get) and retry.")
}
fn args_name_plug(v: &Value) -> bool {
    match v {
        Value::String(s) => s.contains(pn_model::plug::PLUG),
        Value::Array(l) => l.iter().any(args_name_plug),
        Value::Object(o) => o.values().any(args_name_plug),
        _ => false,
    }
}
/// (can be rehearsed, can be taken back together with a batch). Commands that only change the project can do both.
pub(crate) fn reach(tool: &str, a: &Args) -> (bool, bool) {
    if let Some(r) = tools::outside(tool, a.op()) {
        return r;
    }
    match (tool, a.op()) {
        ("project", "validate" | "versions" | "restore" | "recent" | "opened" | "copy" | "paste") | ("history" | "library", "list") | ("library", "apply") | ("prefs", "get" | "presets" | "keymap_get") | ("ui_control", "state" | "menu") => (true, true),
        ("project", "recover") if a.get("path").is_none() => (true, true),
        ("project", "merge") if a.str("a").is_none_or(|x| x == "now") => (true, true),
        ("project", "merge" | "revert" | "seal") => (true, false),
        ("history", "undo" | "revert") if a.get("actor").is_some() || a.op() == "revert" => (true, false),
        ("history", "log" | "runs" | "steps") | ("collab", "list" | "changes" | "follow") => (true, true),
        ("fx", "install" | "uninstall" | "review" | "seal" | "new") => (true, false),
        ("collab", _) | ("recipe", "setup" | "start" | "next" | "stop" | "export" | "eval") => (false, false),
        ("media_import", _) | ("assistants", "connect" | "disconnect") => (true, false),
        ("media_table", "export") => (false, false),
        ("project" | "history" | "media_transcode" | "media_release", _)
        | ("media_proxy", "generate" | "optimize" | "clear" | "mode" | "auto" | "watch")
        // pictures that are kept on this Mac, and work that goes on
        | ("cache" | "tasks", _)
        | ("render_in_place", "start")
        // what a person keeps for every project
        | ("library" | "prefs", _)
        | ("color_manage", "register" | "unregister" | "keep")
        | ("render_preset", "save" | "update" | "remove" | "restore" | "export" | "import")
        | ("audio_record", "start" | "stop" | "cancel" | "allow")
        | ("audio_process", "bounce" | "field_mix" | "separate" | "tts" | "convert")
        | ("audio_bus", "objects")
        | ("sound_library", "index" | "tag" | "forget" | "audition" | "stop")
        | ("lut", "import" | "export" | "convert" | "remove" | "restore")
        | ("grade", "save" | "saved_remove" | "cdl_export" | "amf_export")
        | ("subtitle", "export_srt" | "export")
        | ("transcript", "allow" | "export")
        | ("audio_units", "window")
        | ("openfx", "folders" | "allow" | "block" | "look")
        | ("frame_save", _)
        | ("bin_file", "export")
        | ("diagnostics", "save")
        | ("comp", "macro_save" | "template_save" | "export_camera" | "export_3d")
        | ("title", "template_save" | "template_import")
        | ("render", "start" | "cancel" | "pause" | "resume") => (false, false),
        // a profile of a lens is kept for every project; what it would be is told
        ("lens", "save") | ("model", "install" | "remove" | "provider_add" | "provider_allow" | "provider_key" | "provider_remove" | "generate") => (true, false),
        ("model", "write") => (false, false),
        ("sizing", "save" | "preset_remove") => (false, false),
        // the queue is the project's; what renders is stopped when it is meant
        ("render", "clear" | "remove") => (true, false),
        // what would be copied is counted
        ("media_ingest", _) => (true, false),
        ("light_report", _) if a.get("path").is_some() => (false, false),
        ("color_manage", "hdr10plus" | "hdrvivid" | "dolby") if a.get("to").is_some() => (false, false),
        ("conform", "report") if a.get("path").is_some() => (false, false),
        ("ui_control", _) => (false, true),
        // a command of the interface
        ("command_run", _) if a.str("id").is_some_and(|i| i.contains('.')) => (false, false),
        // they leave out the part outside of the project themselves
        ("interchange", "export") | ("mask", "remove" | "wipe") => (true, false),
        ("render", "add" | "patch") | ("variant", "render") => (true, a.bool("start") == Some(false)),
        _ => (true, true),
    }
}
pub fn find(name: &str) -> Option<&'static ToolDef> {
    tools::all().iter().find(|t| t.name == name)
}
/// Closest names by edit distance.
pub fn nearest<'a>(s: &str, it: impl Iterator<Item = &'a str>) -> Vec<String> {
    fn lev(a: &str, b: &str) -> usize {
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.chars().enumerate() {
            let mut prev = row[0];
            row[0] = i + 1;
            for j in 0..b.len() {
                let t = row[j + 1];
                row[j + 1] = (row[j + 1] + 1).min(row[j] + 1).min(prev + (ca != b[j]) as usize);
                prev = t
            }
        }
        row[b.len()]
    }
    // one within the other is the nearest there is, unless it is a short word that is in many
    let within = |n: &str| n.contains(s) || s.contains(n) && 2 * n.len() >= s.len();
    let mut v: Vec<(usize, String)> = it.map(|n| (if within(n) { 0 } else { lev(s, n) }, n.to_string())).collect();
    v.sort();
    v.into_iter().take(3).map(|x| x.1).collect()
}
/// The one that a word was meant to be, if one is like it: a wrong guess is worse than none.
pub fn meant_by<'a>(s: &str, it: impl Iterator<Item = &'a str>) -> Option<String> {
    let near = nearest(s, it).into_iter().next()?;
    let (a, b): (Vec<char>, Vec<char>) = (s.chars().collect(), near.chars().collect());
    // (it begins alike, has as many letters in their order as two thirds of the longer one, or the one is in the other)
    let begins = a.iter().zip(&b).take_while(|x| x.0 == x.1).count();
    let mut row = vec![0usize; b.len() + 1];
    for x in &a {
        let mut before = 0;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = if x == y { before + 1 } else { up.max(row[j]) };
            before = up
        }
    }
    let (short, long) = (a.len().min(b.len()), a.len().max(b.len()));
    (begins >= 3 || 3 * row[b.len()] >= 2 * long || short >= 3 && (near.contains(s) || s.contains(&near))).then_some(near)
}
/// Arguments as the tool reads them: converted where the meaning is clear, refused with words otherwise (same rules as the MCP layer).
/// Arguments under other names that mean one of the tool's own (duration for dur): there is one word per idea, but the usual others are read.
pub fn rename(t: &ToolDef, v: &mut Value) {
    let own;
    let s = match schemas()[0].get(t.name) {
        Some(s) => s,
        None => {
            own = t.input_schema();
            &own
        }
    };
    let (Some(props), Some(m)) = (s["properties"].as_object(), v.as_object_mut()) else { return };
    // (a profile of checks is a check)
    if t.name == "qc" && !m.contains_key("op") && m.get("profile").is_some_and(|p| p == "spelling") {
        m.insert("op".into(), "spelling".into());
    }
    let op = m.get("op").and_then(Value::as_str).unwrap_or("").to_string();
    let odd: Vec<String> = m.keys().filter(|k| !props.contains_key(*k) || args::other_name_of(t.name, &op, k).is_some()).cloned().collect();
    for k in odd {
        let own = args::other_name_of(t.name, &op, &k).into_iter().chain(args::OTHER_NAMES.iter().filter(|x| x.0 == k).map(|x| x.1));
        let own = own.into_iter().find(|b| props.contains_key(*b) && !m.contains_key(*b));
        let Some(own) = own else { continue };
        let one = |x: &Value| x.as_array().is_none_or(|a| a.len() == 1);
        // a list is not one of something
        if props[own]["type"] != "array" && m.get(&k).is_some_and(|x| !one(x)) {
            continue;
        }
        if let Some(x) = m.shift_remove(&k) {
            let x = match x {
                Value::Array(mut a) if props[own]["type"] != "array" && a.len() == 1 => a.remove(0),
                x => x,
            };
            m.insert(own.into(), x);
        }
    }
}
/// Arguments that belong to the gestures of the interface: that a key is held and its repeats are one undo step is something only the person's
/// hand can say. Every command of an agent or of the command line is a step of its own (a batch makes one step of several), so from them they are
/// unknown arguments, and no schema that they read has them.
pub const GESTURE: &[&str] = &["merge"];
/// `actor`: who calls.
type Schemas = std::collections::HashMap<&'static str, Value>;
/// The schemas of all tools: as they are told, and with what only the interface sends. They are made once; a call reads them.
fn schemas() -> &'static [Schemas; 2] {
    static SCHEMAS: std::sync::OnceLock<[Schemas; 2]> = std::sync::OnceLock::new();
    SCHEMAS.get_or_init(|| [tools::all().iter().map(|t| (t.name, t.input_schema())).collect(), tools::all().iter().map(|t| (t.name, t.whole_schema())).collect()])
}
fn validate(t: &ToolDef, mut v: Value, actor: &str) -> Result<Value> {
    let schemas = &schemas()[(actor == "person") as usize];
    ensure!(v.is_object(), "{}: arguments must be a JSON object", t.name);
    ensure!(t.name != "frame_get" || v["path"].is_null(), "frame_get only looks; frame_save writes the picture to 'path'");
    if let Some(why) = reasons::too_large(&v) {
        bail!("{}: {why}; nothing was changed", t.name)
    }
    rename(t, &mut v);
    let mut own = None;
    // (one that tells of less than there is, as long as that is held back, has a schema of its own)
    let s = schemas.get(t.name).filter(|_| find(t.name).is_none_or(|x| std::ptr::eq(x, t))).unwrap_or_else(|| own.insert(t.input_schema()));
    let mut bad = check::coerce(s, &mut v);
    // (the arguments of the operation, not those of all of them)
    if let Some((op, row)) = v["op"].as_str().and_then(|op| uses::row(t.name, op).map(|r| (op, r))) {
        for b in &mut bad {
            if b.starts_with("unknown argument '") && let Some(i) = b.find(" Valid: ") {
                b.truncate(i);
                *b += &if row.is_empty() { format!(" op={op} takes no arguments of its own") } else { format!(" op={op} takes {}", row.split(' ').filter(|x| s["properties"].get(*x).is_some()).collect::<Vec<_>>().join(", ")) }
            }
        }
    }
    bad.extend(check::inside(t.name, &mut v));
    ensure!(bad.is_empty(), "{}: {}", t.name, bad.join("; "));
    ensure!(t.ops.is_empty() || v["op"].is_string(), "{}: 'op' is required. One of: {}", t.name, t.ops.join(", "));
    Ok(v)
}
