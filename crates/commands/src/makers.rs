//! Who has made what runs later (a workflow, a script, a macro, a job of the queue): it is held to what its maker may do (`Activity::for_all`). A text is known by its mark
//! and never by what it says of itself or where it lies. Kept in Pounce's own folder, where no program writes, and beside each thing that has a place for it.
//!
//! **Nothing is nobody's.** What is not known here, was forgotten, or whose maker was removed, came from elsewhere (`unknown`), and that has the least rights of all: it
//! looks at the project and edits it, and nothing else (`scopes`). It is never whoever's who runs it.
use crate::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Texts that are kept of everybody but the person; the oldest go, and come from elsewhere then. Those of the person are not driven out by others.
const MOST: usize = 4000;
const MOST_OWN: usize = 20_000;
static ONE: Mutex<()> = Mutex::new(());
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Book {
    /// (who, when: seconds since 1970)
    texts: BTreeMap<String, (String, u64)>,
    /// Which device of another machine was behind a name when it last did something here.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    devices: BTreeMap<String, String>,
    /// Pictures of films that agents made something of, which were saved: how long the file is and its mark (`glimpse`), the agents' names and when.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pictures: BTreeMap<String, (Vec<String>, u64)>,
}
fn file() -> PathBuf {
    support_dir().join("Makers.json")
}
/// The book as it lies there; read again when it is another one.
fn read() -> Arc<Book> {
    static KEPT: Mutex<Option<(PathBuf, Seen, Arc<Book>)>> = Mutex::new(None);
    let f = file();
    let Some(now) = Seen::of(&f) else { return Default::default() };
    if let Some(k) = KEPT.lock().as_ref().filter(|k| k.0 == f && k.1 == now) {
        return k.2.clone();
    }
    let mut b: Book = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).map_err(|e| logw!("makers", "{}: {e}", f.display())).ok()).unwrap_or_default();
    b.texts.values_mut().for_each(|x| x.0 = activity::apart(std::mem::take(&mut x.0)));
    let b = Arc::new(b);
    *KEPT.lock() = Some((f, now, b.clone()));
    b
}
fn change(f: impl FnOnce(&mut Book) -> bool) -> Result<()> {
    let _one = ONE.lock();
    let mut b = (*read()).clone();
    if !f(&mut b) {
        return Ok(());
    }
    for (own, most) in [(false, MOST), (true, MOST_OWN)] {
        let its = |b: &Book| b.texts.iter().filter(|x| self::own(&x.1.0) == own).count();
        for _ in most..its(&b) {
            let Some(k) = b.texts.iter().filter(|x| self::own(&x.1.0) == own).min_by_key(|x| x.1.1).map(|x| x.0.clone()) else { break };
            b.texts.remove(&k);
        }
    }
    while b.pictures.len() > MOST {
        let Some(k) = b.pictures.iter().min_by_key(|x| x.1.1).map(|x| x.0.clone()) else { break };
        b.pictures.remove(&k);
    }
    std::fs::create_dir_all(support_dir())?;
    write_atomic(&file(), &serde_json::to_vec_pretty(&b)?)
}
/// The person, with their own hand or at the terminal.
pub(crate) fn own(by: &str) -> bool {
    matches!(by, "person" | "cli")
}
/// The mark of a text.
pub fn hash(text: &str) -> String {
    plain::mark(text.as_bytes())
}
/// The mark of a thing at a place (a workflow of a project, a job of its queue): who has put it there is another question than who has written it.
pub(crate) fn at(place: &str, what: &str) -> String {
    hash(&json!([place, what]).to_string())
}
/// `by` (as `doors::maker` says it) wrote this text here. What the person has written stays theirs, and what they write as well becomes theirs; two agents have
/// both made it.
pub(crate) fn made(hash: &str, by: &str) -> Result<()> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    change(|b| {
        let who = match b.texts.get(hash) {
            Some((w, _)) if own(w) || w == by => return false,
            Some((w, _)) if !own(by) => doors::both(w, by),
            _ => by.to_string(),
        };
        b.texts.insert(hash.into(), (who, now));
        true
    })
}
/// The same of what is said anew each time: whoever says it now has made it.
pub(crate) fn put(hash: &str, by: &str) -> Result<()> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    change(|b| b.texts.insert(hash.into(), (by.into(), now)).is_none_or(|w| w.0 != by))
}
pub(crate) fn of(hash: &str) -> Option<String> {
    read().texts.get(hash).map(|x| x.0.clone())
}
/// Everybody who has made something here.
pub(crate) fn all() -> Vec<String> {
    let mut v: Vec<String> = read().texts.values().map(|x| x.0.clone()).collect();
    v.sort();
    v.dedup();
    v
}
/// It came from elsewhere, and nobody knows from whom: its name, and the mark of what is in it.
pub(crate) fn unknown(name: &str, hash: &str) -> String {
    format!("import:{}{} ({hash})", doors::UNKNOWN, plain_name(name))
}
/// `by` without an agent that is gone; None: it has nothing to do with them.
pub(crate) fn without(by: &str, agent: &str, name: &str, hash: &str) -> Option<String> {
    let who: Vec<&str> = by.strip_prefix("agent:").map(|w| activity::each(w).collect()).unwrap_or_default();
    if !who.contains(&agent) {
        return None;
    }
    let left = who.into_iter().filter(|w| *w != agent).fold(String::new(), |by, w| doors::both(&by, &format!("agent:{w}")));
    Some(doors::both(&left, &unknown(name, hash)))
}
/// This agent is gone: what it made here came from elsewhere, for whoever runs it and for the next one of its name.
pub(crate) fn orphaned(agent: &str) -> Result<()> {
    change(|b| {
        let mut any = b.devices.remove(agent).is_some();
        for (h, x) in b.texts.iter_mut() {
            if let Some(w) = without(&x.0, agent, "a text", h) {
                x.0 = w;
                any = true
            }
        }
        any
    })
}
/// The device of another machine that was behind this name when something was made under it.
pub(crate) fn device(name: &str) -> Option<String> {
    read().devices.get(name).cloned()
}
pub(crate) fn is_device(name: &str, id: &str) -> Result<()> {
    if device(name).as_deref() == Some(id) { Ok(()) } else { change(|b| b.devices.insert(name.into(), id.into()).is_none_or(|w| w != id)) }
}
fn plain_name(name: &str) -> String {
    doors::name_of(name, 60)
}
/// Who stands for what came in a file: the file, by its name and by what it holds. Another one under the same name is another one. Whoever takes it in (`by`, an agent)
/// stands behind it as well: a file is no way round what they may do.
pub(crate) fn of_file(name: &str, hash: &str, by: &str) -> String {
    doors::both(&format!("import:{} ({hash})", plain_name(name)), by)
}
// ------------------------------------------------------------------ the library
/// What lies in Pounce's own folder (`support_dir`), place by place, and how who made a thing of it is known: what the person keeps for every project
/// is known by what it holds (`library_kept`, `library_used`: what the person makes of it later is also of the agents who made it), or has a maker
/// of its own (`by`), or reaches no film, or is not of the library at all. A place that is added fails `every_place_of_the_library_has_its_maker`
/// until it is here.
pub const LIBRARY: &[(&str, &str)] = &[
    // known by what they hold: who made them stands behind what is made of them
    ("Grades", "kept: looks and the nine memories (grade op=save, op=load)"),
    ("NodePresets.json", "kept: presets of nodes (grade_node op=preset_save, op=preset_apply)"),
    ("Templates", "kept: templates of titles and graphics, and of projects (title op=template_save, comp_save; template_apply, fx type=template:; project_template op=save, op=new)"),
    ("Render Presets", "kept: render presets of one's own (render_preset op=save, op=import; op=apply)"),
    ("Library.json", "kept: presets of effects, titles, transitions, generators and captions of one's own and the defaults of effects added later (library, fx type=own:)"),
    ("ProjectPresets.json", "kept: presets of projects, the default one too (project_template op=preset_save; preset_apply, project op=new)"),
    ("LUTs", "kept: the LUTs of the library (lut op=import; lut op=apply, grade op=look)"),
    ("SizingPresets.json", "kept: presets of sizing (sizing op=save, op=apply)"),
    ("Ingest Presets", "kept: presets of ingests, which also say how recordings look (media_manage op=ingest_save; op=ingest)"),
    ("Photo Exports", "kept: presets of photo exports (photo op=export_save; photo op=export)"),
    ("Macros", "by: macros say who made them (Macro::by); macros of compositions are kept (comp op=macro_save, op=macro_add)"),
    ("Nodes", "kept: custom nodes (comp op=script_save; comp op=add kind=custom)"),
    ("Color Spaces", "kept: colour spaces of one's own (color_manage op=register); a project carries a copy of those it uses, and the step that takes one in is of who made it"),
    // a maker of their own
    ("Scripts", "by: Kept::by and the book"),
    ("Recipes", "by: the book and Reviews.json"),
    ("Reviews.json", "by: who reviewed a recipe"),
    ("Reviewed scripts.json", "by: what the person reviewed"),
    ("Hooks.json", "by: Hook::by"),
    ("Running hooks", "by: hooks of the person that run"),
    ("Controls.json", "by: every binding says who set it"),
    ("Plug-ins", "by: plug.rs Plug::by"),
    ("openfx.json", "by: what the person allowed of plug-ins of others"),
    ("vst3-plugins.json", "no film: what was found of plug-ins of sound on this Mac"),
    ("audio-units.json", "no film: what was found of plug-ins of sound on this Mac"),
    ("Programs", "by: who wrote a program of a custom node (pn_engine::code)"),
    ("Makers.json", "the book itself"),
    ("Voices.json", "by: what the person said about voices of real people, which nobody else writes; what speaks is noted where it speaks"),
    ("Providers", "by: programs that the person has put on this Mac and allowed, which nobody else does; what one of them makes says who made it"),
    ("Providers.json", "by: what the person has allowed of them, and what was spent for whom"),
    ("Provider runs", "no film: what a provider is given and gives while it runs; what comes of it says who made it"),
    (".Providers.lock", "no film: held while Providers.json is written"),
    // what reaches no film, of the person's own
    ("Keywords.json", "no film: words that media are found by"),
    ("Settings Presets", "no film: settings of the application"),
    ("settings.json", "no film: settings of the application"),
    ("SharedBins.json", "no film: places of media shared between projects; what is used of them is the media's"),
    ("Calibrations", "no film: what the displays of this Mac do, as they were measured (the LUT of one is for a display, in LUTs)"),
    ("Speakers.json", "no film: names of speakers that transcripts know"),
    ("sounds.json", "no film: sounds of the library that the person heard"),
    ("Folders.json", "no film: folders that agents may reach"),
    ("Libraries.json", "no film: libraries of projects"),
    ("Paths.json", "no film: where things were found"),
    ("fonts.json", "no film: fonts that were looked at"),
    ("layout.txt", "no film: the window"),
    ("Recent.json", "no film: projects that were open"),
    ("Updates.json", "no film: versions of Pounce"),
    ("Cache.json", "no film: what is kept to be faster"),
    ("Assistant", "no film: the assistant of the window: what the person agreed to, its conversations by name"),
    ("mcp-token", "no film: the key of the connection of agents"),
    ("Remote", "no film: devices that are paired"),
    ("Along.json", "no film: files that the person lets go along with films, and those that somebody chose for one"),
    ("Capture Cards", "no film: plug-ins for the inputs of video cards: what comes through them is recorded by the person"),
    ("Video Outputs", "no film: plug-ins for the outputs of video cards: they show it"),
    ("Networks", "no film: networks installed on this Mac; what one makes is noted by the network (by_network)"),
    ("Panels", "no film: panels of others"),
    ("Agreed panels.json", "no film: what the person has agreed to for each of them"),
    ("Graphics", "no film: HTML graphics installed; a template of them is used by name and its fields are the clip's"),
    ("Proofs", "no film: LUTs made for proofs on this Mac"),
    // what is of projects, not of the library
    ("Projects", "of projects: their history, log of calls, notices"),
    ("Autosave", "of projects: unsaved work"),
    ("Unsaved", "of projects: unsaved work"),
    ("Removed", "of projects: what was thrown away"),
    ("Films", "of projects: films that were opened"),
    ("Stills", "of projects: stills of projects without a file"),
    ("stills", "of projects: stills"),
    ("Sound", "of projects: recordings of projects without a file"),
    ("Tethered", "of projects: photographs of a camera that could not be written into their folder yet"),
    ("Renders", "of projects: renders"),
    ("Handoffs", "of projects: hand-offs"),
    ("Posters", "of projects: their pictures in lists"),
    ("Reviews", "of projects: pages of review"),
    ("Open", "of projects: what is open"),
    ("Named", "of projects: names"),
    ("Elsewhere", "of projects: what came from elsewhere"),
    ("from elsewhere", "of projects: what came from elsewhere"),
    ("session.json", "of the session: what was open"),
    ("put-aside", "of projects: unsaved work that was put aside"),
    ("without-a-name", "no film: files that renders left without a name"),
];
/// Whoever calls now (and the agents who stand behind the call: `by_ai::behind`) kept this thing of the library (`store`: a place of `LIBRARY`), with
/// agents who made what it was made of (`of`: names without "agent:"). Once an agent made what it holds, it stays theirs: whoever keeps it again
/// keeps it with them (`doors::both`).
pub(crate) fn library_kept(store: &str, text: &[u8], of: &[String]) {
    let mut by = pn_model::actor();
    for a in pn_model::by_ai::agents_behind().iter().chain(of) {
        by = doors::both(&by, &format!("agent:{a}"))
    }
    let key = at(store, &plain::mark(text));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let r = change(|b| {
        let who = match b.texts.get(&key) {
            Some((w, _)) if *w == by => return false,
            Some((w, _)) => doors::both(w, &by),
            None => by.clone(),
        };
        b.texts.insert(key.clone(), (who, now));
        true
    });
    if let Err(e) = r {
        logw!("makers", "{store}: {e:#}")
    }
}
/// A call takes this thing of the library: what it makes of it is also of the agents who made it (`by_ai::made_with`).
pub(crate) fn library_used(store: &str, text: &[u8]) {
    let agents = library_agents(store, text);
    if !agents.is_empty() {
        pn_model::by_ai::made_with(&agents)
    }
}
/// The person has kept this thing of the library, and nobody else.
pub(crate) fn library_own(store: &str, text: &[u8]) -> bool {
    of(&at(store, &plain::mark(text))).is_some_and(|by| own(&by))
}
/// The agents who made a thing of the library (names without "agent:").
pub(crate) fn library_agents(store: &str, text: &[u8]) -> Vec<String> {
    agents_by(store, &plain::mark(text))
}
fn agents_by(store: &str, mark: &str) -> Vec<String> {
    let Some(by) = of(&at(store, mark)) else { return vec![] };
    by.strip_prefix("agent:").map(|w| activity::each(w).filter(|n| !n.starts_with(doors::IMPORTED)).map(str::to_string).collect()).unwrap_or_default()
}
/// A thing of the library that is one entry of a file of several (a preset of a list), by what it holds: its keys in their order, whatever order it was
/// written in.
pub(crate) fn entry(v: &impl serde::Serialize) -> Vec<u8> {
    fn sorted(v: Value) -> Value {
        match v {
            Value::Object(o) => {
                let mut l: Vec<(String, Value)> = o.into_iter().map(|(k, x)| (k, sorted(x))).collect();
                l.sort_by(|a, b| a.0.cmp(&b.0));
                Value::Object(l.into_iter().collect())
            }
            Value::Array(a) => Value::Array(a.into_iter().map(sorted).collect()),
            x => x,
        }
    }
    serde_json::to_value(v).map(sorted).map(|v| v.to_string().into_bytes()).unwrap_or_default()
}
/// The call takes what is of a clip (its settings, those of its group and of its recording): what it makes of it is also of the agents who made those.
pub(crate) fn taken_of(c: &pn_model::Clip, group: Option<&pn_model::GradeGroup>, media: &pn_model::MediaItem) {
    let all = [Some(&c.by_ai), group.map(|g| &g.by_ai), Some(&media.by_ai)];
    pn_model::by_ai::made_with(&all.into_iter().flatten().flat_map(|ai| agents_of(ai, &pn_model::copies::TAKEN)).collect::<Vec<_>>())
}
/// The agents of what was done of these kinds (`pn_model::by_ai::KINDS`) to what a thing of the library is made of.
pub(crate) fn agents_of(ai: &pn_model::by_ai::ByAi, kinds: &[&str]) -> Vec<String> {
    ai.iter().filter(|(_, w)| kinds.iter().any(|k| w.contains(*k))).map(|(a, _)| a.clone()).collect()
}
/// Files of the library that a call names (a LUT, a look, a template by its path; "lut:" and a path), files anywhere that a look or an edit went into
/// (`comes_back`), and colour spaces of the library by their names: what it makes of them is also of the agents who made them (`file_used`), wherever
/// the call names them.
pub(crate) fn named_in(tool: &str, args: &Value) {
    let root = support_dir();
    let spaces = pn_engine::spaces::library();
    // (what lies where it writes is replaced, and nothing is taken of it)
    let written = files::by_role(tool, args["op"].as_str().unwrap_or(""), args, &|r| matches!(r, files::Role::Write(_) | files::Role::Render));
    let mut f = |s: &str| {
        if let Some(o) = spaces.spaces.iter().find(|o| sys::same_name(&o.id, s) || o.marked() == s) {
            return file_used("Color Spaces", &pn_engine::spaces::file_of(&o.id));
        }
        let s = s.strip_prefix("lut:").unwrap_or(s);
        if s.starts_with(['/', '~']) {
            let at = abs_path(s);
            if comes_back(&at) && !written.contains(&at) {
                file_used(FILE, &at)
            }
        }
        let Some(rest) = s.starts_with('/').then(|| std::path::Path::new(s).strip_prefix(&root).ok()).flatten() else { return };
        let store = rest.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
        if LIBRARY.iter().any(|l| l.0 == store && l.1.starts_with("kept")) && std::path::Path::new(s).is_file() {
            file_used(&store, std::path::Path::new(s))
        }
    };
    walk(args, &mut f, 0)
}
/// Every text of the arguments of a call.
fn walk(v: &Value, f: &mut dyn FnMut(&str), deep: u32) {
    match v {
        Value::String(s) if s.len() < 4096 => f(s),
        Value::Array(l) if deep < 8 => l.iter().take(1000).for_each(|x| walk(x, f, deep + 1)),
        Value::Object(o) if deep < 8 => o.values().take(1000).for_each(|x| walk(x, f, deep + 1)),
        _ => {}
    }
}
/// The agents who made what an address of the project names (a clip, an effect, a node, a group, a strip of the mixer; with a parameter behind it or not): what is
/// taken of it is theirs where it goes.
pub fn who_made(app: &App, addr: &str) -> Vec<String> {
    let p = app.project();
    let of = |ai: &pn_model::by_ai::ByAi| agents_of(ai, &pn_model::copies::TAKEN);
    let (kind, rest) = addr.split_once(':').unwrap_or((addr, ""));
    let id = rest.split(['/', '.']).next().and_then(|n| n.parse::<pn_base::Id>().ok()).unwrap_or(0);
    let is = |c: &pn_model::Clip| match kind {
        "clip" | "title" | "node" | "generator" => c.id == id,
        "fx" => c.fx.iter().chain(&c.afx).any(|e| e.id == id),
        _ => false,
    };
    let tracks = || p.sequences.values().flat_map(|q| q.tracks());
    let mut who: Vec<String> = tracks().flat_map(|t| &t.clips).filter(|c| is(c)).flat_map(|c| of(&c.by_ai)).collect();
    who.extend(p.groups.iter().filter(|g| matches!(kind, "group" | "node") && g.id == id).flat_map(|g| of(&g.by_ai)));
    who.extend(tracks().filter(|t| kind == "track" && t.id == id).flat_map(|t| of(&t.by_ai)));
    who.extend(p.active().filter(|_| kind.starts_with("master") || kind == "bus").map(|q| of(&q.by_ai)).unwrap_or_default());
    who
}
/// Whoever keeps something in the library keeps it with the agents who made what it is made of: the clips, effects, nodes and groups that the call names
/// (`library_kept` asks who stands behind the call). Of a call without names, of the clips that are selected.
pub(crate) fn kept_of(app: &App, tool: &str, args: &Value) {
    const KEEPS: &[&str] = &["save", "update", "duplicate"];
    const STORES: &[&str] = &["library", "title", "sizing", "comp", "grade_node", "grade", "lens", "project_template", "render_preset", "photo", "subtitle", "fx"];
    let op = args["op"].as_str().unwrap_or("");
    if !STORES.contains(&tool) || !op.split('_').any(|w| KEEPS.contains(&w)) {
        return;
    }
    let (mut who, mut any) = (vec![], false);
    walk(
        args,
        &mut |s| {
            any |= s.split_once(':').is_some_and(|x| matches!(x.0, "clip" | "title" | "node" | "generator" | "fx" | "group"));
            who.extend(who_made(app, s))
        },
        0,
    );
    if !any {
        app.selection().iter().for_each(|c| who.extend(who_made(app, &format!("clip:{c}"))))
    }
    pn_model::by_ai::made_with(&who)
}
// ------------------------------------------------------------------ files that looks and edits go by
/// Where the book keeps files that a command wrote for whoever asked for it, by what they hold, wherever they lie and whatever they are called.
const FILE: &str = "a file";
/// A file by which a look or an edit leaves a project and comes into another one (or the same): a LUT, a correction, a template, a macro of a composition, a timeline, captions.
fn comes_back(f: &std::path::Path) -> bool {
    let e = file_ext(&f.to_string_lossy());
    let is = |x: &str| x == e;
    pn_color::lut_text::FILES.into_iter().chain(["cdl", "cc", "ccc", "amf"]).chain(files::TEMPLATE.iter().chain(files::MACRO).copied()).any(is) || pn_interchange::FORMATS.iter().any(|x| x.import && x.exts.iter().copied().any(is))
}
/// A command wrote this file (`files::put`). What an agent wrote, and what is made of what an agent made (the commands say it with `by_ai::made_with`
/// before they write: `look_of`, `film_of`), is also theirs where it comes back.
pub(crate) fn wrote(f: &std::path::Path) {
    if comes_back(f) && (pn_model::actor().starts_with("agent:") || !pn_model::by_ai::agents_behind().is_empty()) {
        file_kept(FILE, f, &[])
    }
    let who = pn_model::by_ai::agents_behind();
    if is_picture(f) && !who.is_empty() {
        picture_kept(f, who)
    }
}
fn is_picture(f: &std::path::Path) -> bool {
    let e = file_ext(&f.to_string_lossy());
    // (photos are written as AVIF too, and those that are made of others as DNG)
    files::PICTURES.contains(&e.as_str()) || matches!(e.as_str(), "avif" | "dng")
}
/// What a picture is known by: how long its file is, and its ends. (Of a thousand that are brought in none is read for it whose length is not that of one that was kept.)
fn glimpse(f: &std::path::Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    const END: u64 = 64 << 10;
    let (mut r, n) = bounded::open(f).ok()?;
    let mut b = vec![];
    r.by_ref().take(END).read_to_end(&mut b).ok()?;
    r.seek(SeekFrom::Start(n.saturating_sub(END).max(END.min(n)))).ok()?;
    r.take(END).read_to_end(&mut b).ok()?;
    Some(format!("{n}:{}", plain::mark(&b)))
}
/// A picture of what these agents made was saved.
fn picture_kept(f: &std::path::Path, mut who: Vec<String>) {
    let Some(k) = glimpse(f) else { return };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let r = change(|b| {
        who.extend(b.pictures.get(&k).map(|x| x.0.clone()).unwrap_or_default());
        who.sort();
        who.dedup();
        b.pictures.insert(k.clone(), (who, now));
        true
    });
    if let Err(e) = r {
        logw!("makers", "{}: {e:#}", f.display())
    }
}
/// The agents of whose work a medium that comes in is a picture (`by_ai::files_are_known_by`).
pub(crate) fn of_picture(m: &pn_model::MediaItem) -> Vec<String> {
    let (b, f) = (read(), std::path::Path::new(&m.path));
    if b.pictures.is_empty() || !is_picture(f) {
        return vec![];
    }
    let known = |n: u64| {
        let long = format!("{n}:");
        b.pictures.range(long.clone()..).next().is_some_and(|x| x.0.starts_with(&long))
    };
    let of = |f: &std::path::Path| glimpse(f).and_then(|k| b.pictures.get(&k)).map(|x| x.0.clone()).unwrap_or_default();
    // (pictures that are numbered one after the other come in as one recording)
    let run = match m.info.pictures() {
        pn_model::Pictures::Run { first, frames, .. } => pn_base::numbered::Numbered::any(f).map(|n| (n, first..first + frames as i64)),
        _ => None,
    };
    let Some((n, run)) = run else { return if known(m.info.file_size) { of(f) } else { vec![] } };
    let mut who: Vec<String> = run.map(|k| n.path(k)).filter(|f| f.metadata().is_ok_and(|m| known(m.len()))).flat_map(|f| of(&f)).collect();
    who.sort();
    who.dedup();
    who
}
/// Runs what saves frames of a timeline: they are also of the agents who made something that is seen in them.
pub(crate) fn frames_of<R>(app: &App, q: &pn_model::Sequence, at: &[Time], f: impl FnOnce() -> R) -> R {
    let p = app.project();
    let mut who: Vec<String> = at.iter().flat_map(|t| pn_model::by_ai::read(&p, q, (*t, *t + q.rate.frame_dur()), &mut |_, _| {})).map(|x| x.0).collect();
    who.sort();
    who.dedup();
    pn_model::by_ai::behind(&who, f)
}
/// Runs what writes photos of albums into a file: they are also of the agents who made something that is seen in them.
pub(crate) fn photos_of<'a, R>(p: &pn_model::Project, list: impl IntoIterator<Item = (&'a pn_model::Sequence, &'a pn_model::Clip)>, f: impl FnOnce() -> R) -> R {
    let mut who: Vec<String> = list.into_iter().flat_map(|(q, c)| in_photo(p, q, c)).collect();
    who.sort();
    who.dedup();
    pn_model::by_ai::behind(&who, f)
}
/// Runs what makes a photo of others (several in one, one with less noise, one that is larger) and writes it: it is of the agent who asks for it, and of those who made one of the others. (It is made of their files: who
/// edited one in its album has made nothing of that.)
pub(crate) fn made_of<'a, R>(p: &pn_model::Project, photos: impl IntoIterator<Item = &'a pn_model::Clip>, f: impl FnOnce() -> R) -> R {
    let mut who: Vec<String> = photos.into_iter().filter_map(|c| p.media.get(&c.media)).flat_map(|m| m.by_ai.keys().cloned()).collect();
    who.extend(pn_model::actor().strip_prefix("agent:").map(String::from));
    who.sort();
    who.dedup();
    pn_model::by_ai::behind(&who, f)
}
/// The agents who made something that is seen in a photo as its album shows it. Who put it into an album, made that or arranged it, or named the photo, has made nothing of it.
fn in_photo(p: &pn_model::Project, q: &pn_model::Sequence, c: &pn_model::Clip) -> Vec<String> {
    let t = tiles::middle(q, c);
    let read = |p: &pn_model::Project, q: &pn_model::Sequence| pn_model::by_ai::read(p, q, (t, t + q.rate.frame_dur()), &mut |_, _| {}).into_iter().filter(|x| !matches!(x.1.as_str(), "speed" | "sound" | "names")).map(|x| x.0).collect::<Vec<_>>();
    if read(p, q).is_empty() {
        return vec![];
    }
    const SEEN: &[&str] = &["picture", "colour", "effects", "text"];
    let only = |ai: &mut pn_model::by_ai::ByAi, kinds: &[&str]| ai.retain(|_, w| {
        w.retain(|k| kinds.contains(&k.as_str()));
        !w.is_empty()
    });
    let (mut p, mut q) = (p.clone(), q.clone());
    only(&mut p.by_ai, SEEN);
    // (an album has no size of its own, and no time: of the album as a whole its look is seen)
    only(&mut q.by_ai, &["colour", "effects"]);
    q.audio.clear();
    for t in q.video.iter_mut() {
        let t = Arc::make_mut(t);
        only(&mut t.by_ai, SEEN);
        t.clips.iter_mut().filter(|k| k.id == c.id).for_each(|k| only(&mut Arc::make_mut(k).by_ai, SEEN))
    }
    read(&p, &q)
}
/// The call takes the captions of these tracks: what it makes of them is also of the agents who wrote some.
pub(crate) fn captions_of(q: &pn_model::Sequence, tracks: &[pn_base::Id]) {
    let of = q.subs.iter().filter(|t| tracks.contains(&t.id));
    let who = of.flat_map(|t| std::iter::once(&t.by_ai).chain(t.clips.iter().map(|c| &c.by_ai))).flat_map(|ai| ai.keys().cloned()).collect::<Vec<_>>();
    pn_model::by_ai::made_with(&who)
}
/// The call takes the LUT that lies here, by its name or its path.
pub(crate) fn lut_used(f: &std::path::Path) {
    file_used(FILE, f);
    if f.starts_with(support_dir().join("LUTs")) {
        file_used("LUTs", f)
    }
}
/// The call takes the look of a clip (its own, that of its group and of its recording): what it makes of it is also of the agents who made that.
pub(crate) fn look_of(p: &pn_model::Project, c: &pn_model::Clip) {
    let group = p.groups.iter().find(|g| c.group != 0 && g.id == c.group).map(|g| &g.by_ai);
    let all = [Some(&c.by_ai), group, p.media.get(&c.media).map(|m| &m.by_ai)];
    let mut who: Vec<String> = all.into_iter().flatten().flat_map(|ai| agents_of(ai, &["colour", "effects"])).collect();
    // (and whose values it follows by expressions)
    who.extend(pn_model::by_ai::follows(p, c).into_iter().filter(|x| matches!(x.1, "colour" | "effects")).map(|x| x.0));
    pn_model::by_ai::made_with(&who)
}
/// The call takes a timeline as it is cut: what it makes of it is also of every agent who made something of it.
pub(crate) fn film_of(p: &pn_model::Project, q: &pn_model::Sequence) {
    let film = pn_model::by_ai::read(p, q, (Time::ZERO, q.duration()), &mut |_, _| {});
    pn_model::by_ai::made_with(&film.into_iter().map(|x| x.0).collect::<Vec<_>>())
}
/// The same of a file of the library, by what it holds now.
pub(crate) fn file_used(store: &str, f: &std::path::Path) {
    if let Some(m) = marked(f) {
        pn_model::by_ai::made_with(&agents_by(store, &m))
    }
}
/// The mark of what a file holds. (A LUT whose strength is dragged is named by every call of the drag: it is read once, until it is another one.)
fn marked(f: &std::path::Path) -> Option<String> {
    static KEPT: Mutex<Vec<(PathBuf, Seen, String)>> = Mutex::new(vec![]);
    let now = Seen::of(f)?;
    if let Some(k) = KEPT.lock().iter().find(|k| k.0 == f && k.1 == now) {
        return Some(k.2.clone());
    }
    let m = plain::mark(&pn_base::bounded::read(f, 64 << 20).ok()?);
    let mut k = KEPT.lock();
    k.retain(|x| x.0 != f);
    k.truncate(31);
    k.insert(0, (f.to_path_buf(), now, m.clone()));
    Some(m)
}
pub(crate) fn file_kept(store: &str, f: &std::path::Path, of: &[String]) {
    if let Ok(b) = pn_base::bounded::read(f, 64 << 20) {
        library_kept(store, &b, of)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Every place of Pounce's own folder that the sources name (`support_dir().join(…)`, `support_path().join(…)`, by a text or a constant of the
    /// file) is in `LIBRARY`, which says how who made a thing of it is known, or why that reaches no film. A new store of the library fails here.
    #[test]
    fn every_place_of_the_library_has_its_maker() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
        let mut files = vec![];
        fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if p.is_dir() && n != "tests" && n != "target" && n != "v041" {
                    walk(&p, out)
                } else if n.ends_with(".rs") {
                    out.push(p)
                }
            }
        }
        walk(std::path::Path::new(root), &mut files);
        let mut bad = vec![];
        let mut seen = 0;
        for f in files.iter().filter(|f| f.components().any(|c| c.as_os_str() == "src")) {
            let text = std::fs::read_to_string(f).unwrap_or_default();
            let text = text.split("#[cfg(test)]").next().unwrap_or("");
            for at in ["support_dir().join(", "support_path().join("] {
                for (i, _) in text.match_indices(at) {
                    let rest = &text[i + at.len()..];
                    let name = if let Some(r) = rest.strip_prefix('"') {
                        r.split('"').next().unwrap_or("").to_string()
                    } else if let Some(r) = rest.strip_prefix("format!(\"") {
                        r.split(['/', '{', '"']).next().unwrap_or("").to_string()
                    } else {
                        // a constant of the file
                        let c: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                        let def = format!("const {c}: &str = \"");
                        match text.find(&def) {
                            Some(j) => text[j + def.len()..].split('"').next().unwrap_or("").to_string(),
                            None => continue,
                        }
                    };
                    let first = name.split('/').next().unwrap_or("").to_string();
                    if first.is_empty() || first.starts_with("x.") || first.starts_with("mac-") {
                        continue;
                    }
                    seen += 1;
                    if !LIBRARY.iter().any(|l| l.0 == first) {
                        bad.push(format!("{}: {first}", f.display()))
                    }
                }
            }
        }
        assert!(seen > 60, "{seen}");
        bad.sort();
        bad.dedup();
        assert!(bad.is_empty(), "places of the library that say nothing of who made what is in them (makers::LIBRARY):\n{}", bad.join("\n"));
    }
    #[test]
    fn a_text_has_its_maker() {
        let _home = Home::new();
        let (a, b) = (hash("a"), hash("b"));
        assert!(of(&a).is_none() && a != b && a.len() == 64);
        made(&a, "agent:x").unwrap();
        made(&a, "agent:x").unwrap();
        assert_eq!(of(&a).as_deref(), Some("agent:x"));
        made(&a, "agent:y").unwrap();
        assert_eq!(of(&a).as_deref(), Some("agent:x\ny"));
        made(&a, "person").unwrap();
        made(&a, "agent:z").unwrap();
        assert!(of(&a).as_deref() == Some("person") && of(&b).is_none());
        assert_eq!(of_file("one\n + two", &a, "person"), format!("import:one two ({a})"));
        assert_eq!(of_file("one", &a, "agent:x"), format!("agent:{}one ({a})\nx", doors::IMPORTED));
    }
    /// A book of Pounce up to 0.5.0, in which several who made a thing are one text: read as a list, and kept as one from then on.
    #[test]
    fn an_old_book_is_read_as_lists() {
        let _home = Home::new();
        std::fs::create_dir_all(support_dir()).unwrap();
        std::fs::write(file(), json!({"texts": {"a": ["agent:x + y", 1], "b": ["agent:x", 2], "c": ["agent:panel Evil + panel Looks", 3], "d": ["person", 4]}}).to_string()).unwrap();
        let who = |h: &str| of(h).unwrap();
        assert_eq!((who("a"), who("b"), who("c"), who("d")), ("agent:x\ny".into(), "agent:x".into(), "agent:panel Evil + panel Looks".into(), "person".into()));
        made("a", "agent:z").unwrap();
        assert_eq!(who("a"), "agent:x\ny\nz");
        assert!(std::fs::read_to_string(file()).unwrap().contains("agent:x\\ny\\nz"), "kept as a list");
    }
    /// What an agent made that is gone is from elsewhere; what others made with it is theirs and from elsewhere.
    #[test]
    fn who_is_gone_leaves_nothing_of_their_own() {
        let _home = Home::new();
        let [a, b, c] = ["a", "b", "c"].map(hash);
        made(&a, "agent:pad").unwrap();
        made(&b, "agent:pad").unwrap();
        made(&b, "agent:x").unwrap();
        made(&c, "agent:pads").unwrap();
        orphaned("pad").unwrap();
        assert!(of(&a).unwrap().starts_with(&format!("import:{}", doors::UNKNOWN)), "{:?}", of(&a));
        let both = of(&b).unwrap();
        assert!(both.starts_with("agent:x\n") && both.contains(doors::UNKNOWN), "{both}");
        assert_eq!(of(&c).as_deref(), Some("agent:pads"));
        is_device("remote Pad", "1").unwrap();
        assert_eq!(device("remote Pad").as_deref(), Some("1"));
        orphaned("remote Pad").unwrap();
        assert!(device("remote Pad").is_none());
    }
    /// An agent that writes thousands of texts drives out its own, and none of the person's.
    #[test]
    fn nobody_is_driven_out_by_others() {
        let _home = Home::new();
        made(&hash("mine"), "person").unwrap();
        let mut texts: BTreeMap<String, (String, u64)> = read().texts.clone();
        texts.extend((0..MOST).map(|i| (hash(&i.to_string()), ("agent:x".to_string(), u32::MAX as u64 + i as u64))));
        std::fs::write(file(), json!({"texts": texts}).to_string()).unwrap();
        made(&hash("one more"), "agent:x").unwrap();
        assert!(of(&hash("mine")).is_some() && read().texts.len() == MOST + 1, "{}", read().texts.len());
        assert!(of(&hash("one more")).is_none() && of(&hash("0")).is_some(), "the oldest of theirs went");
    }
}
