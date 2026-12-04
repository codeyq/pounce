//! Programs of custom nodes on this Mac (comp-custom), under the rule of plug-ins (fx-plugin): a program that a project, a template or a macro brings from
//! elsewhere is code of a stranger. It reaches the compiler of this process only after a person has reviewed it here, and then first in a process of its own,
//! in so much time and memory (`pn_gpu::apart`). What a person (or their agent, or the CLI) writes into a node here is theirs: written is reviewed.
//!
//! A program is known by a mark that only this Mac can make (HMAC-SHA-256 with a key of the library), so that a project cannot say that it was reviewed here;
//! what was written is kept as its mark, what was reviewed with its text as well (it is compiled anew when macOS is another one).
use pn_base::*;
use parking_lot::Mutex;
use pn_model::code_here::{self, Not};
use pn_model::pixel_code;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Marks of what was written here that are kept; the oldest go.
const MOST_OWN: usize = 20_000;
/// Reviews that are kept, with their texts.
const MOST_REVIEWED: usize = 500;
/// A folder of the library of its own (that of plug-ins holds plug-ins).
fn folder() -> PathBuf {
    support_dir().join("Programs")
}
fn book_file() -> PathBuf {
    folder().join("Code.json")
}
fn key_file() -> PathBuf {
    folder().join("Code.key")
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    mark: String,
    by: String,
    at: u64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Reviewed {
    mark: String,
    /// All of it: it is compiled again where macOS is another one.
    text: String,
    by: String,
    at: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    note: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    own: Vec<Own>,
    reviewed: Vec<Reviewed>,
    /// What was compiled apart, by this system and what the compiler was given.
    compiled: Vec<String>,
}
/// What is known on this Mac, of one home.
struct Here {
    key: [u8; 32],
    book: Book,
    own: HashSet<String>,
    reviewed: HashSet<String>,
    compiled: HashSet<String>,
    /// Being compiled apart, by mark.
    compiling: HashSet<String>,
    /// What the compiler did not take in this session, by mark.
    refused: HashMap<String, String>,
    /// What came from elsewhere and nobody reviewed: written again by an agent it is no less a stranger's.
    strangers: HashSet<String>,
}
static HERE: std::sync::LazyLock<Mutex<HashMap<Option<Arc<Path>>, Here>>> = std::sync::LazyLock::new(Default::default);
static ONE: Mutex<()> = Mutex::new(());

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
/// The key of this Mac: made once, readable by its owner alone.
fn key() -> [u8; 32] {
    use std::os::unix::fs::PermissionsExt;
    if let Some(k) = std::fs::read(key_file()).ok().and_then(|b| <[u8; 32]>::try_from(b.as_slice()).ok()) {
        return k;
    }
    let k = sys::unguessable::<32>();
    let put = || -> Result<()> {
        std::fs::create_dir_all(folder())?;
        write_atomic(&key_file(), &k)?;
        std::fs::set_permissions(key_file(), std::fs::Permissions::from_mode(0o600))?;
        Ok(())
    };
    if let Err(e) = put() {
        logw!("code", "{e:#}")
    }
    k
}
fn load() -> Here {
    let book: Book = std::fs::read(book_file()).ok().and_then(|b| serde_json::from_slice(&b).map_err(|e| logw!("code", "{}: {e}", book_file().display())).ok()).unwrap_or_default();
    Here {
        key: key(),
        own: book.own.iter().map(|o| o.mark.clone()).collect(),
        reviewed: book.reviewed.iter().map(|r| r.mark.clone()).collect(),
        compiled: book.compiled.iter().cloned().collect(),
        book,
        compiling: HashSet::new(),
        refused: HashMap::new(),
        strangers: HashSet::new(),
    }
}
fn with<R>(f: impl FnOnce(&mut Here) -> R) -> R {
    let mut all = HERE.lock();
    let h = all.entry(own_home()).or_insert_with(load);
    f(h)
}
fn keep(h: &Here) {
    let _one = ONE.lock();
    let b = serde_json::to_vec_pretty(&h.book).unwrap_or_default();
    if let Err(e) = std::fs::create_dir_all(folder()).map_err(AnyError::from).and_then(|_| write_atomic(&book_file(), &b)) {
        logw!("code", "{e:#}")
    }
}
fn mark(h: &Here, text: &str) -> String {
    hex(&sys::hmac(&h.key, &[b"pounce code ", text.as_bytes()]))
}
/// What the compiler is given, by this system: another one compiles otherwise.
fn compiled_mark(p: &pixel_code::Program) -> String {
    hex(&sys::hmac(sys::about(c"kern.osversion").as_bytes(), &[pn_render::comp::code_source(p).as_bytes()]))
}
/// What a program is on this Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Written here.
    Own,
    Reviewed,
    /// From elsewhere, and nobody reviewed it.
    Stranger,
}
pub fn state(text: &str) -> State {
    with(|h| {
        let m = mark(h, text);
        match () {
            _ if h.own.contains(&m) => State::Own,
            _ if h.reviewed.contains(&m) => State::Reviewed,
            _ => State::Stranger,
        }
    })
}
/// What the renderer is told (`code_here`).
fn judge(text: &str) -> Result<(), Not> {
    let soon = with(|h| {
        let m = mark(h, text);
        if h.own.contains(&m) {
            return Ok(None);
        }
        if !h.reviewed.contains(&m) {
            return Err(Not::Unreviewed);
        }
        if let Some(w) = h.refused.get(&m) {
            return Err(Not::Refused(w.clone()));
        }
        if h.compiling.contains(&m) {
            return Err(Not::Compiling);
        }
        let Ok(p) = &*pixel_code::program(text) else { return Ok(None) };
        if h.compiled.contains(&compiled_mark(p)) {
            return Ok(None);
        }
        // (reviewed before an update of macOS: compiled apart once more, meanwhile it is not drawn)
        h.compiling.insert(m.clone());
        Ok(Some(m))
    })?;
    match soon {
        None => Ok(()),
        Some(m) => {
            let text = text.to_string();
            sys::spawn("pounce.code", sys::Qos::Utility, move || {
                let r = pn_gpu::autorelease(|| apart(&text));
                with(|h| {
                    h.compiling.remove(&m);
                    if let Err(e) = r {
                        h.refused.insert(m, e)
                    } else {
                        None
                    }
                });
                code_here::changed();
                crate::plug::tell()
            });
            Err(Not::Compiling)
        }
    }
}
/// Compiles it in a process of its own, in so much time and memory; then here. What is taken is known as that, for this system.
fn apart(text: &str) -> std::result::Result<(), String> {
    let p = match &*pixel_code::program(text) {
        Ok(p) => p.clone(),
        Err(e) => return Err(e.to_string()),
    };
    let cm = compiled_mark(&p);
    if !with(|h| h.compiled.contains(&cm)) {
        match pn_render::comp::code_check(&p, pn_gpu::apart::LIMITS) {
            Ok(t) => logi!("code", "a program of a custom node: compiled apart in {:.1} s and {} MB", t.time.as_secs_f64(), t.memory >> 20),
            Err(e) => {
                loge!("code", "{e}: {e:?}");
                return Err(e.to_string());
            }
        }
        with(|h| {
            h.compiled.insert(cm.clone());
            h.book.compiled.retain(|x| *x != cm);
            h.book.compiled.push(cm);
            let n = h.book.compiled.len().saturating_sub(MOST_REVIEWED);
            h.book.compiled.drain(..n);
            keep(h)
        });
    }
    if let Err(e) = pn_render::comp::code_compile(&p) {
        logw!("code", "{e:#}")
    }
    Ok(())
}
/// Written into a node here by `by`; `person`: by the person at this Mac. What an agent writes that came from elsewhere unreviewed stays a stranger's.
/// True: it is the writer's own.
pub fn written(text: &str, by: &str, person: bool) -> bool {
    if text.trim().is_empty() || pixel_code::program(text).is_err() {
        return false;
    }
    let mut new = false;
    let own = with(|h| {
        let m = mark(h, text);
        if h.own.contains(&m) || h.reviewed.contains(&m) {
            return true;
        }
        if !person && h.strangers.contains(&m) {
            return false;
        }
        new = true;
        h.strangers.remove(&m);
        h.own.insert(m.clone());
        h.book.own.push(Own { mark: m, by: by.into(), at: now() });
        let n = h.book.own.len().saturating_sub(MOST_OWN);
        for o in h.book.own.drain(..n) {
            h.own.remove(&o.mark);
        }
        keep(h);
        true
    });
    if new {
        code_here::changed();
        // (what was drawn without it a moment ago is drawn again)
        crate::plug::tell()
    }
    own
}
/// Programs that came from elsewhere (a project that was opened): what of them nobody reviewed here stays a stranger's when an agent writes it again.
pub fn came<'t>(texts: impl IntoIterator<Item = &'t str>) {
    with(|h| {
        for t in texts {
            let m = mark(h, t);
            if !h.own.contains(&m) && !h.reviewed.contains(&m) {
                h.strangers.insert(m);
            }
        }
    })
}
/// A person has reviewed exactly this text: now the compiler sees it, first apart.
pub fn review(text: &str, by: &str, note: &str) -> Result<State> {
    if let Err(e) = &*pixel_code::program(text) {
        bail!("there is nothing sound to review: {e}")
    }
    let was = state(text);
    if was != State::Stranger {
        return Ok(was);
    }
    apart(text).map_err(|e| anyhow!("the program is not reviewed: {e}"))?;
    with(|h| {
        let m = mark(h, text);
        h.refused.remove(&m);
        h.strangers.remove(&m);
        h.reviewed.insert(m.clone());
        h.book.reviewed.retain(|r| r.mark != m);
        h.book.reviewed.push(Reviewed { mark: m, text: text.into(), by: by.into(), at: now(), note: note.into() });
        let n = h.book.reviewed.len().saturating_sub(MOST_REVIEWED);
        for r in h.book.reviewed.drain(..n) {
            h.reviewed.remove(&r.mark);
        }
        keep(h)
    });
    code_here::changed();
    crate::plug::tell();
    Ok(State::Reviewed)
}
/// When the program begins: the renderer asks here from now on, and what was reviewed and is not compiled for this system yet is compiled apart in the
/// background (not in the way of the engine), then made here.
pub fn start() {
    code_here::judge(judge);
    let texts: Vec<String> = with(|h| h.book.reviewed.iter().map(|r| r.text.clone()).collect());
    if texts.is_empty() {
        return;
    }
    sys::spawn("pounce.code.start", sys::Qos::Utility, move || {
        for t in texts {
            // (asking is what has it compiled apart; a delivery waits for it, the viewer draws it when it is there)
            if judge(&t).is_ok()
                && let Ok(p) = &*pixel_code::program(&t)
                && let Err(e) = pn_gpu::autorelease(|| pn_render::comp::code_compile(p))
            {
                logw!("code", "{e:#}")
            }
        }
    });
}
