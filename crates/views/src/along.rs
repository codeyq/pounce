//! Files that stay behind when a film is archived, packed or copied, because they are not those that it was made with as far as it knows (`pn_engine::carry::here`): the person is
//! shown them by their names and lets them go along, or not. File › Files that stay behind asks at any time, Archive project before it begins. All of it is `media_relink op=along`.
use crate::session::Session;
use crate::win::Ask;
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::bound::Here;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

pub const CMD: &str = "project.along";
pub const STRINGS: &[Entry] = &[
    ("along.title", "Let these files go along with the project?", "允许这些文件随项目一起带走吗？"),
    ("along.why", "A project can come from somebody else and name any file of this Mac. So these files stay here when the project is archived, packed or copied, until you let them go along.", "项目可能来自他人，并指向本机的任意文件。因此在你允许之前，归档、打包或复制项目时，这些文件会留在本机。"),
    ("along.other", "Changed since the project had them, or only ever named by it:", "在项目用过之后有改动，或项目只记录了名称："),
    ("along.named", "Known to the project by their place alone:", "项目只知道所在位置："),
    ("along.in", "{folder}: {names}", "{folder}：{names}"),
    ("along.more", "and {n} more", "另有 {n} 个"),
    ("along.leave", "Leave here", "留在本机"),
    ("along.take", "Let go along", "一起带走"),
    ("along.none", "Every file goes along with the project", "所有文件都会随项目带走"),
    ("along.lacks", "Not everything is in the archive", "归档中缺少部分内容"),
    ("along.lacks_one", "{name}: {why}", "{name}：{why}"),
    ("along.lacks_why", "The archive does not have these. Keep the originals:", "归档中没有以下内容，请保留原件："),
    ("along.failed", "The project was not archived", "项目没有归档"),
    ("along.done", "Files that go along from now on: {n}", "今后会随项目带走的文件：{n} 个"),
];
/// What an archive that is made is called by among tasks.
pub const ICON: &str = "archive";
/// Files of one question: whoever agrees has read their names, each of them (it scrolls).
const FILES: usize = 400;
/// Names of one line of something else.
const NAMES: usize = 8;
/// Names of what is not in an archive: all of them, in a question that scrolls. (The list of contents of the archive has those beyond.)
const LACKS: usize = 2000;
/// What was asked for: the files alone, or an archive into this folder.
type Look = (Here, Option<PathBuf>);
type Answer = Arc<Mutex<Option<(Look, std::result::Result<Value, String>)>>>;
#[derive(Default)]
pub struct Along {
    came: Answer,
    /// An archive that was made, and what is not in it: each by its name, with the reason.
    pub lacks: Arc<Mutex<Option<(PathBuf, Vec<(String, String)>)>>>,
    /// An archive that was not made, of which project, and why.
    pub failed: Arc<Mutex<Option<(Here, PathBuf, String)>>>,
    /// Files that the person was asked about before it began, and left here.
    left: Vec<PathBuf>,
}
/// What the person has just left here by their own answer they know.
pub fn known(s: &Session) -> impl Fn(&(String, String)) -> bool + use<> {
    let left: Vec<String> = s.win.stay.left.iter().map(|f| file_name(&f.to_string_lossy()).to_string()).collect();
    move |(what, why)| why.contains(pn_engine::carry::looked::STAYS) && left.iter().any(|n| what.contains(n.as_str()) || why.contains(n.as_str()))
}
/// What is not in an archive: each name once, those of which the same is said in one line.
fn lines(left: &[(String, String)]) -> Vec<String> {
    let mut by: Vec<(&str, Vec<&str>, usize)> = vec![];
    let mut at: BTreeMap<&str, usize> = BTreeMap::new();
    for (n, why) in left {
        let i = *at.entry(n).or_insert_with(|| {
            by.push((n, vec![], 0));
            by.len() - 1
        });
        // (two of one name are two)
        match by[i].1.contains(&why.as_str()) {
            true if by[i].1[0] == why => by[i].2 += 1,
            true => {}
            false => by[i].1.push(why),
        }
    }
    let more = by.len().saturating_sub(LACKS);
    by.truncate(LACKS);
    let mut of: Vec<(String, Vec<String>)> = vec![];
    let mut line: BTreeMap<String, usize> = BTreeMap::new();
    for (n, why, again) in by {
        let mut words: Vec<String> = vec![];
        for w in why.iter().map(|w| crate::said::why(w)) {
            if !words.contains(&w) {
                words.push(w)
            }
        }
        let why = words.join("; ");
        let name = plain::shown(n);
        let name = if again > 0 { format!("{name} ({})", again + 1) } else { name };
        let i = *line.entry(why.clone()).or_insert_with(|| {
            of.push((why, vec![]));
            of.len() - 1
        });
        of[i].1.push(name)
    }
    let mut out: Vec<String> = of.into_iter().map(|(why, names)| trf("along.lacks_one", &[("name", &names.join(", ")), ("why", &why)])).collect();
    if more > 0 {
        out.push(trf("along.more", &[("n", &more.to_string())]))
    }
    out
}
/// Names of one line.
pub fn some(names: &[String]) -> String {
    let mut v: Vec<String> = names.iter().take(NAMES).map(|n| plain::shown(n)).collect();
    if names.len() > NAMES {
        v.push(trf("along.more", &[("n", &(names.len() - NAMES).to_string())]))
    }
    v.join(", ")
}
/// What an archive does not have is told by whoever made it, and stays until it was read.
fn told(s: &mut Session, ui: &mut Ui) {
    let failed = s.win.stay.failed.lock().take();
    if let Some((here, dir, why)) = failed {
        // (whoever does not read it may wipe the card)
        let folder = plain::shown(&with_tilde(&dir.to_string_lossy()));
        s.win.ask.push_back(Ask {
            key: "unarchived",
            secret: String::new(),
            title: tr("along.failed").text.into(),
            body: trf("along.lacks_one", &[("name", &folder), ("why", &crate::said::told(&why))]),
            safe: tr("ui.ok").text.into(),
            proceed: tr("leave.retry").text.into(),
            then: Box::new(move |s, ui| {
                if s.meant(ui, &here) {
                    look(s, ui, Some(dir))
                }
            }),
            otherwise: None,
            cancel: None,
        });
        ui.relayout()
    }
    let Some((dir, left)) = s.win.stay.lacks.lock().take() else { return };
    let lines = lines(&left);
    s.win.ask.push_back(Ask {
        key: "lacks",
        secret: String::new(),
        title: tr("along.lacks").text.into(),
        body: format!("{}\n{}", tr("along.lacks_why").text, lines.join("\n")),
        safe: tr("ui.ok").text.into(),
        proceed: tr("start.show").text.into(),
        then: Box::new(move |_, ui| ui.plat.reveal(&dir)),
        otherwise: None,
        cancel: None,
    });
    ui.relayout()
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if id != CMD {
        return false;
    }
    if crate::verbs::acts(phase) {
        look(s, ui, None)
    }
    true
}
/// Which files stay behind is looked for; then the person is asked, and what was to be archived is.
pub fn look(s: &mut Session, ui: &mut Ui, archive: Option<PathBuf>) {
    let (app, here, wake, out) = (s.app.clone(), s.app.here(), ui.waker(), s.win.stay.came.clone());
    let who = app.activity.operated_by();
    sys::spawn("pounce.along.look", sys::Qos::UserInitiated, move || {
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        let r = app.activity.for_driver(who, || app.for_project(&here, || app.call(&c, "media_relink", json!({"op": "along"})))).map(|o| o.json).map_err(|e| format!("{e:#}"));
        *out.lock() = Some(((here, archive), r));
        wake.wake()
    });
}
/// Once per pass: what was found.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    told(s, ui);
    let Some(((here, archive), r)) = s.win.stay.came.lock().take() else { return };
    if !s.meant(ui, &here) {
        return;
    }
    let o = match r {
        Ok(o) => o,
        Err(e) => return s.refused(ui, "media_relink", None, &e),
    };
    s.win.stay.left.clear();
    // (what no item of the pool is, the project names by its place)
    let files: Vec<File> = o["stay"].as_array().into_iter().flatten().filter_map(|x| Some((x["id"].is_null(), x["path"].as_str()?.into()))).collect();
    match archive {
        None if files.is_empty() => s.toast(ui, Toast::new(ToastKind::Ok, tr("along.none").text.to_string())),
        Some(dir) if files.is_empty() => crate::verbs::document::archive(s, ui, dir),
        archive => ask(s, ui, files, archive),
    }
}
/// A file that stays; whether the project knows its place alone.
type File = (bool, PathBuf);
/// What one question names: the lines of it, and the files, each of which is named; the rest is another question.
fn named(mut files: Vec<File>) -> (Vec<String>, Vec<PathBuf>, Vec<File>) {
    let folder = |f: &PathBuf| f.parent().map(PathBuf::from).unwrap_or_default();
    files.sort_by_key(|(named, f)| (*named, folder(f), f.clone()));
    let rest = files.split_off(files.len().min(FILES));
    let mut lines = vec![];
    for (kind, of) in [(false, "along.other"), (true, "along.named")] {
        let mut by: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
        for f in files.iter().filter(|f| f.0 == kind).map(|f| &f.1) {
            by.entry(folder(f)).or_default().push(plain::shown(file_name(&f.to_string_lossy())))
        }
        if !by.is_empty() {
            lines.push(tr(of).text.to_string())
        }
        lines.extend(by.into_iter().map(|(d, names)| trf("along.in", &[("folder", &plain::shown(&with_tilde(&d.to_string_lossy()))), ("names", &names.join(", "))])))
    }
    (lines, files.into_iter().map(|f| f.1).collect(), rest)
}
fn ask(s: &mut Session, ui: &mut Ui, files: Vec<File>, archive: Option<PathBuf>) {
    let (lines, these, rest) = named(files);
    let on = |s: &mut Session, ui: &mut Ui, rest: Vec<File>, archive: Option<PathBuf>| match archive {
        _ if !rest.is_empty() => ask(s, ui, rest, archive),
        Some(dir) => crate::verbs::document::archive(s, ui, dir),
        None => {}
    };
    let (rest2, archive2, left) = (rest.clone(), archive.clone(), these.clone());
    s.win.ask.push_back(Ask {
        key: "along",
        secret: String::new(),
        title: tr("along.title").text.into(),
        body: format!("{}\n{}", tr("along.why").text, lines.join("\n")),
        safe: tr("along.leave").text.into(),
        proceed: tr("along.take").text.into(),
        then: Box::new(move |s, ui| {
            if s.run(ui, "media_relink", json!({"op": "along", "paths": these})).is_some() {
                s.toast(ui, Toast::new(ToastKind::Ok, trf("along.done", &[("n", &these.len().to_string())])));
                on(s, ui, rest, archive)
            }
        }),
        otherwise: Some(Box::new(move |s, ui| {
            s.win.stay.left.extend(left);
            on(s, ui, rest2, archive2)
        })),
        cancel: Some(Box::new(|_, _| {})),
    });
    ui.relayout()
}
