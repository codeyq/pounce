//! A film in a folder that a service keeps the same on several computers (`collab op=cloud`; collab-cloud): what of it is here and what lies in the cloud, what others will not
//! have, copies that came of two computers writing at once and how they become one film again. Pounce asks no service anything: the folder is looked at, what is fetched the
//! system fetches. Every step says what it needs, how many bytes go over the network, and what happens without one; a step that costs bytes is not taken by a call that does not
//! say how many.
use crate::*;
use pn_model::serialize::load_project;
use pn_model::synced::{self, Here};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// So long nothing comes before it is said that the network may be away, milliseconds. (A test is not as patient.)
#[doc(hidden)]
pub static PATIENCE: AtomicU64 = AtomicU64::new(120_000);
/// More files are counted, and not listed.
const LISTED: usize = 50;

struct File {
    media: Id,
    name: String,
    path: PathBuf,
    /// How large it is as far as is known.
    bytes: u64,
    here: Here,
    /// The others have it as well.
    inside: bool,
    /// A smaller copy of it is here.
    proxy: bool,
}
fn files(p: &Project, keeper: Option<&str>) -> Vec<File> {
    // (asked once of every folder)
    let mut of: std::collections::HashMap<PathBuf, Option<String>> = Default::default();
    let mut inside = |f: &Path| keeper.is_some() && f.parent().is_some_and(|d| of.entry(d.into()).or_insert_with(|| synced::keeper(f)).as_deref() == keeper);
    p.media
        .values()
        .filter(|m| !m.path.is_empty())
        .map(|m| {
            let path = PathBuf::from(&m.path);
            // (as large as it was imported: of one that is on its way the item knows what lies there by now)
            let size = if m.growing { 0 } else { m.imported().file_size };
            let here = synced::here(&path, size);
            let bytes = match here {
                Here::Whole(n) | Here::Cloud(n) => n,
                Here::Coming(n) => size.max(n),
                Here::Gone => size,
            };
            File { media: m.id, name: m.name.clone(), inside: inside(&path), proxy: !m.proxy_path.is_empty() && matches!(synced::here(Path::new(&m.proxy_path), 0), Here::Whole(_)), path, bytes, here }
        })
        .collect()
}
/// Copies of the film that were brought in: by what was in them.
fn done_at(p: &Project) -> PathBuf {
    versions::home(p).join("joined.json")
}
fn done(p: &Project) -> Vec<String> {
    pn_base::bounded::read(&done_at(p), pn_base::bounded::DOCUMENT).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn mark(f: &Path) -> Option<String> {
    pn_base::bounded::read(f, pn_base::bounded::PROJECT).ok().map(|b| plain::mark(&b))
}
struct Copy {
    path: PathBuf,
    /// It is the film itself, as somebody else has written it since it was read here.
    film: bool,
    /// What is in it has been brought in.
    joined: bool,
    /// It can be read: not all of one that is still on its way can.
    whole: bool,
}
/// Copies that came of two computers writing at once, and the film itself where others wrote it.
fn copies(app: &App, p: &Project, film: &Path) -> Vec<Copy> {
    let was = done(p);
    let doc = &app.engine.doc;
    let of = |path: PathBuf, film: bool| Copy { joined: mark(&path).is_some_and(|m| was.contains(&m)), whole: !matches!(synced::here(&path, 0), Here::Cloud(_)) && load_project(&path).is_ok_and(|q| q.foreign.damage().is_empty()), path, film };
    let changed = doc.shared().is_none() && doc.changed_on_disk().is_some();
    changed.then(|| of(film.into(), true)).into_iter().chain(synced::copies(film, &p.uuid).into_iter().map(|f| of(f, false))).collect()
}
fn size(n: u64) -> String {
    pn_engine::ingest::size(n)
}
fn total(v: &[&File]) -> u64 {
    v.iter().map(|f| f.bytes).sum()
}
fn listed(v: &[&File]) -> Vec<Value> {
    v.iter().take(LISTED).map(|f| json!({"media": format!("media:{}", f.media), "name": f.name, "path": f.path, "bytes": f.bytes})).collect()
}
fn film(app: &App) -> Result<PathBuf> {
    app.engine.doc.path().context("the project has no file yet: project(op=save_as) gives it one, in the folder that is kept in step (iCloud Drive, Dropbox or the like)")
}
fn look(app: &App) -> Result<Value> {
    let (film, p) = (film(app)?, app.project());
    let keeper = synced::keeper(&film);
    let by = keeper.clone().unwrap_or_else(|| "no service that is known here".into());
    let all = files(&p, keeper.as_deref());
    let some = |f: &dyn Fn(&File) -> bool| all.iter().filter(|x| f(x)).collect::<Vec<&File>>();
    let far = some(&|f| matches!(f.here, Here::Cloud(_)));
    let coming = some(&|f| matches!(f.here, Here::Coming(_)));
    let gone = some(&|f| f.here == Here::Gone);
    let outside = some(&|f| keeper.is_some() && !f.inside && f.here != Here::Gone);
    let copies = copies(app, &p, &film);
    let open: Vec<&Copy> = copies.iter().filter(|c| !c.joined && c.whole).collect();
    let dir = film.parent().unwrap_or(Path::new("/"));
    let stem = file_stem(&film.to_string_lossy()).to_string();
    let mut steps = vec![];
    let mut step = |name: &str, does: String, needs: &str, bytes: Option<u64>, offline: &str, tool: &str, args: Value| {
        steps.push(json!({"step": name, "does": does, "needs": needs, "bytes": bytes, "costs": bytes.map_or("as large as what is made".into(), |b| if b == 0 { "nothing goes over the network".to_string() } else { format!("{} over the network", size(b)) }), "offline": offline, "call": {"tool": tool, "args": args}}))
    };
    if !far.is_empty() {
        let n = total(&far);
        step("bring", format!("{} recordings that lie in the cloud come onto this Mac", far.len()), &format!("the network, and {by} at work"), Some(n), "they stay in the cloud: clips of them show their proxies where those are here, and are not waited for", "collab", json!({"op": "cloud", "step": "bring", "bytes": n}))
    }
    if !open.is_empty() {
        step("join", format!("{} copies that came of two computers writing at once become one film with this one, object by object", open.len()), "nothing: the copies are here", Some(0), "it works as it does with a network; what comes of it goes to the others when there is one again", "collab", json!({"op": "cloud", "step": "join", "bytes": 0}))
    }
    if !outside.is_empty() {
        let n = total(&outside);
        step("gather", format!("{} recordings that lie elsewhere are copied into the folder: the others do not have them", outside.len()), "room in the folder", Some(n), "they are copied, and go to the others when there is a network again", "media_manage", json!({"op": "copy", "to": dir.join("Media")}))
    }
    if keeper.is_some() {
        step("hand_off", "a package with proxies alone, for whoever is to work on the film without its recordings; what they make comes home with project_package(op=return)".into(), "proxies of the recordings (media_proxy op=generate)", None, "it is written here, and goes to the others when there is a network again", "project_package", json!({"op": "handoff", "path": dir.join(format!("{stem}.pouncepkg"))}));
        step("page", "one page that shows the cut and takes comments, for whoever opens it in a browser; they come back with review(op=collect)".into(), "nothing", None, "it is written here, and goes to the others when there is a network again", "review", json!({"op": "publish", "path": dir.join(format!("{stem} review.html"))}));
    }
    let mut o = json!({
        "film": film, "kept_by": keeper, "steps": steps,
        "in_the_cloud": {"files": far.len(), "bytes": total(&far), "with_proxy": far.iter().filter(|f| f.proxy).count(), "list": listed(&far)},
        "coming": {"files": coming.len(), "bytes": total(&coming), "list": listed(&coming)},
        "not_here": {"files": gone.len(), "list": listed(&gone)},
        "only_here": {"files": outside.len(), "bytes": total(&outside), "list": listed(&outside)},
        "copies": copies.iter().map(|c| json!({"path": c.path, "is_the_film": c.film, "joined": c.joined, "state": if c.whole { "it can be read" } else { "it is not all here yet, or damaged: nothing is done with it" }})).collect::<Vec<_>>(),
        "note": "Pounce asks no service anything: this is what the disk says. What is saved here the service takes to the others",
    });
    if keeper.is_none() {
        o["warning"] = json!("the film lies in no folder that a known service keeps in step: what is said of others holds where one does all the same")
    }
    if app.engine.doc.shared().is_some() && keeper.is_some() {
        o["warning"] = json!("the film is shared (collab op=share) in a folder that is kept in step: others see what is saved and locked as late as the service brings it, so locks hold nobody back in time. Work in turns, or share it on a disk of the network; copies that come of it are joined here")
    }
    Ok(o)
}
/// What lies in the cloud comes here. The system fetches a file when it is read; here one byte of each is.
fn bring(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    let (film, p) = (film(app)?, app.project());
    let all = files(&p, synced::keeper(&film).as_deref());
    let far: Vec<&File> = all.iter().filter(|f| matches!(f.here, Here::Cloud(_))).collect();
    let bytes = total(&far);
    if far.is_empty() {
        return Ok(json!({"brought": 0, "bytes": 0, "note": "nothing of the film lies in the cloud"}));
    }
    ensure!(a.i64("bytes") == Some(bytes as i64), "{} files come over the network, {} in all: bytes={bytes} says that this is known. Nothing was fetched", far.len(), size(bytes));
    // (several at once, and not all: where the network is away each waits as long as the system does)
    let todo = Arc::new(Mutex::new(far.iter().map(|f| f.path.clone()).rev().collect::<Vec<_>>()));
    for _ in 0..far.len().min(8) {
        let todo = todo.clone();
        std::thread::spawn(move || {
            use std::io::Read;
            let next = || todo.lock().pop();
            while let Some(f) = next() {
                let _ = std::fs::File::open(f).and_then(|mut f| f.read(&mut [0]));
            }
        });
    }
    let (mut last, mut came) = (Instant::now(), 0);
    loop {
        let here: Vec<&&File> = far.iter().filter(|f| matches!(synced::here(&f.path, 0), Here::Whole(_))).collect();
        let n: u64 = here.iter().map(|f| f.bytes).sum();
        if here.len() > came {
            (last, came) = (Instant::now(), here.len())
        }
        (c.progress)(n as f64 / bytes.max(1) as f64, "fetching");
        let away = last.elapsed() >= Duration::from_millis(PATIENCE.load(Ordering::Relaxed));
        if came == far.len() || away || (c.cancelled)() {
            todo.lock().clear();
            app.engine.doc.refresh_offline();
            let mut o = json!({"brought": came, "of": far.len(), "bytes": n});
            if came < far.len() {
                let why = if away { "nothing has come for a while: the network may be away, or the service does not run" } else { "cancelled" };
                o["still_in_the_cloud"] = json!(far.len() - came);
                o["note"] = json!(format!("{why}. What has come stays; the rest stays in the cloud, and what the system has begun it goes on with by itself"))
            }
            return Ok(o);
        }
        std::thread::sleep(Duration::from_millis(100))
    }
}
/// Copies that came of two computers writing at once become one film with this one: from the state in which they parted, object by object (`project op=merge`).
fn join(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    let (film, p) = (film(app)?, app.project());
    let one = a.str("copy").map(abs_path);
    let all = copies(app, &p, &film);
    if let Some(f) = &one {
        ensure!(all.iter().any(|c| c.path == *f), "{} is no copy of this film that a service made: collab(op=cloud) lists those; project(op=merge) joins any two files", f.display())
    }
    let todo: Vec<&Copy> = all.iter().filter(|c| one.as_ref().map_or(!c.joined, |f| c.path == *f)).collect();
    if todo.is_empty() {
        return Ok(json!({"joined": [], "note": "there is no copy that was not brought in already"}));
    }
    let word = |v: &Value| match v.as_str() {
        Some("mine") => json!("a"),
        Some("theirs") => json!("b"),
        _ => v.clone(),
    };
    let mut out = vec![];
    for x in todo {
        let mut o = json!({"copy": x.path, "is_the_film": x.film});
        if !x.whole {
            o["done"] = json!(false);
            o["note"] = json!("it is not all here yet, or damaged: nothing was done with it. Try again when the service has brought it");
            out.push(o);
            continue;
        }
        let (theirs, bytes) = (load_project(&x.path)?, pn_base::bounded::read(&x.path, pn_base::bounded::PROJECT)?);
        let m = Some(plain::mark(&bytes));
        // where the two parted: among the states that lie beside the film for that, and those that are kept
        let kept = versions::points(&app.project()).into_iter().map(|p| p.path);
        let (ours, files) = app.engine.doc.for_joining();
        let sides = [synced::Side { film: &ours, files }, synced::Side { film: &theirs, files: vec![hash64(&bytes, 0)] }];
        // (a copy that was brought in before is one, on this computer or on another)
        let Some(base) = synced::parted(&film, &sides[0], &sides[1], kept.chain(all.iter().map(|c| c.path.clone())).chain([film.clone()])) else {
            o["done"] = json!(false);
            o["note"] = json!("in which state the two parted is not known here: nothing was done. project(op=merge, base=a state that both come from, b=the copy) joins them; diff(op=compare) shows what differs");
            out.push(o);
            continue;
        };
        let mut args = json!({"op": "merge", "base": base, "b": x.path, "label": "Bring in a copy"});
        if let Some(v) = a.get("prefer") {
            args["prefer"] = word(v)
        }
        if let Some(r) = a.get("resolve").and_then(Value::as_object) {
            args["resolve"] = r.iter().map(|(k, v)| (k.clone(), word(v))).collect::<serde_json::Map<_, _>>().into()
        }
        let r = app.call(c, "project", args)?.json;
        if r["merged"] == false {
            o["done"] = json!(false);
            o["conflicts"] = r["conflicts"].clone();
            o["note"] = json!("both changed these: nothing was changed. prefer=mine or theirs for all of them, resolve={\"<key>\": \"mine\" | \"theirs\"} for each");
            out.push(o);
            continue;
        }
        if synced::keeper(&film).is_some() {
            app.engine.doc.joined(bytes)
        }
        let mut l = done(&p);
        if let Some(m) = m.filter(|m| !l.contains(m)) {
            l.push(m);
            let n = l.len().saturating_sub(200);
            l.drain(..n);
            let f = done_at(&p);
            if let Some(d) = f.parent() {
                std::fs::create_dir_all(d)?
            }
            write_atomic(&f, &serde_json::to_vec(&l)?)?
        }
        for k in ["diff", "settled", "kept", "mended"] {
            if r.get(k).is_some_and(|v| !v.is_null()) {
                o[k] = r[k].clone()
            }
        }
        o["done"] = json!(true);
        o["note"] = json!(if x.film { "what others wrote into the film is in what is open; project(op=save, overwrite=true) writes both (what is there is kept)" } else { "what was in the copy is in what is open, as one step; the copy stays where it is until somebody removes it" });
        out.push(o)
    }
    Ok(json!({"joined": out, "bytes": 0}))
}
pub(crate) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    match a.str("step") {
        None => look(app),
        Some("bring") => bring(app, c, a),
        _ => join(app, c, a),
    }
}
