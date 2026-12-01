//! Letting go of files, so that cards and disks can be ejected.
use super::*;
use pn_engine::copies::{self, real};
use pn_engine::files::{Volume, VolumeKind};
use std::path::{Path, PathBuf};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "media_release", title: "Release media / eject", zh: "释放素材 / 推出", core: false, ro: false, destr: true, idem: true, ops: &[],
            desc: "Let go of media files so that their card or disk can be ejected: files are closed, reading ahead and preparing of sound stop. Give volume (path of a volume or folder, see media_browse op=volumes), bin or ids. Returns released (files) and busy: [{what, state, why}] when something still uses them: the viewer plays (playing), a job renders (rendering), a copy of camera media reads or writes them (copying, with done and of), a file is being read (reading); nothing is released then. eject=true also unmounts the volume (gracefully) when nothing is busy; ejected names it when it went out, else busy has what the system says (system); never the startup volume, one with the project, the caches or a render that is not done, and not in a batch or dry run. The media stay in the project; what is used again opens its file again.",
            schema: || obj(json!({"volume": st("Volume or folder."), "bin": st("Bin id or name."), "ids": strs("media:7 ..."), "eject": boolean("Unmount the volume; needs the person's approval.")})), run: release }.into(),
    ]
}
fn within(f: &str, under: &[PathBuf]) -> bool {
    !f.is_empty() && under.iter().any(|u| Path::new(f).starts_with(u))
}
/// What plays, renders or copies from these places: [{what, state, why}]. Their files are not let go of, whoever asks.
pub fn in_use(app: &App, under: &[PathBuf]) -> Vec<Value> {
    let uses = |p: &Project, s: &Sequence| pn_engine::damage::files_of(p, s).iter().any(|f| within(f, under));
    let mut busy: Vec<Value> = vec![];
    for (what, pb) in [("timeline", &app.engine.playback), ("source", &app.engine.source)] {
        let proj = pb.project();
        if pb.is_playing() && pb.sequence().is_some_and(|s| uses(&proj, &s)) {
            busy.push(json!({"what": what, "state": "playing", "why": "the viewer plays it; pause it first"}));
        }
    }
    for (id, name) in app.engine.exporter.rendering(&|p, s| uses(p, s)) {
        busy.push(json!({"what": format!("job:{id}"), "state": "rendering", "name": name, "why": format!("{name} is being rendered; wait for it or cancel it")}));
    }
    let places: Vec<PathBuf> = under.iter().map(|u| real(u)).collect();
    for c in copies::running() {
        let (from, to) = c.touches(&places);
        if from || to {
            let dir = if from { "from" } else { "to" };
            busy.push(json!({"what": "copy", "state": "copying", "direction": dir, "done": c.done, "of": c.of, "why": format!("files are being copied {dir} it ({} of {} are done); wait for it or cancel the copy", c.done, c.of)}));
        }
    }
    busy
}
fn release(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let mut under: Vec<PathBuf> = vec![];
    if let Some(v) = a.str("volume") {
        under.push(abs_path(v));
    }
    let mut ids = a.ids("ids", "media")?;
    if let Some(b) = a.get("bin") {
        let b = super::media::bin_of(&p, b)?;
        // with the bins inside it
        let mut bins = vec![b];
        let mut k = 0;
        while k < bins.len() {
            let outer = bins[k];
            bins.extend(p.bins.iter().filter(|x| x.parent == outer).map(|x| x.id).filter(|x| *x != b));
            k += 1;
        }
        ids.extend(p.media.values().filter(|m| bins.contains(&m.bin)).map(|m| m.id));
    }
    crate::there::media(&p, &ids)?;
    under.extend(ids.iter().filter_map(|i| p.media.get(i)).map(|m| PathBuf::from(&m.path)));
    ensure!(!under.is_empty(), "nothing to release: give volume, bin or ids");
    let eject = a.bool("eject") == Some(true);
    let mut volume = None;
    if eject {
        // decided before anything is let go of
        let alone = !crate::DRY.get() && a.bool("dry_run") != Some(true) && crate::BATCH.with(|b| b.borrow().is_none());
        ensure!(alone, "a volume is only ejected by a call of its own, not in a batch or dry run; nothing was done");
        let v = a.str("volume").map(abs_path).context("eject needs 'volume'")?;
        volume = Some(ejectable(&v, &app.engine.files.disks().volumes(), &kept(app)).map_err(|e| anyhow!("{e}"))?);
    }
    let mine = |f: &str| within(f, &under);
    let mut busy = in_use(app, &under);
    let mut released = vec![];
    if busy.is_empty() {
        // what is in the decoders right now takes a moment
        let t = std::time::Instant::now();
        let mut left: Vec<PathBuf>;
        loop {
            left = under.iter().flat_map(|u| app.engine.frames.release(u)).collect();
            if left.is_empty() || t.elapsed() > std::time::Duration::from_secs(3) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        busy.extend(
            left.iter()
                .map(|f| json!({"what": f, "state": "reading", "why": "it is still being read (pictures or sound are prepared); try again in a moment"})),
        );
        released =
            p.media.values().filter(|m| mine(&m.path) && !left.iter().any(|f| f == Path::new(&m.path))).map(|m| m.path.clone()).collect();
    }
    let mut ejected = None;
    if let Some(v) = volume.filter(|_| busy.is_empty()) {
        life::check()?;
        match app.engine.files.disks().unmount(&v)? {
            (true, _) => ejected = Some(v.name.clone()),
            (false, says) => busy.push(json!({"what": v.path, "state": "system", "why": format!("{} could not be ejected: {says}", v.name), "says": says})),
        }
        app.engine.files.refresh(&v.path);
    }
    let mut o = json!({"released": released, "busy": busy, "ok": busy.is_empty()});
    if let Some(n) = ejected {
        o["ejected"] = json!(n);
    }
    Ok(o.into())
}
/// What has to stay reachable.
#[derive(Clone, Debug, PartialEq)]
pub enum Kept {
    Caches,
    Settings,
    Project,
    Pounce,
    /// A render that is not done writes there.
    Job(Id),
}
/// Why a volume is not ejected at all.
#[derive(Clone, Debug, PartialEq)]
pub enum Stays {
    NoVolume(PathBuf),
    Internal(String),
    Kept { name: String, what: Kept, at: PathBuf },
}
impl std::fmt::Display for Stays {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Stays::NoVolume(p) => write!(f, "{} is not a volume", p.display()),
            Stays::Internal(n) => write!(f, "{n} is an internal disk and is not ejected"),
            Stays::Kept { name, what, at } => {
                let what = match what {
                    Kept::Caches => "the caches are".to_string(),
                    Kept::Settings => "the settings of Pounce are".into(),
                    Kept::Project => "the project is".into(),
                    Kept::Pounce => "Pounce is".into(),
                    Kept::Job(id) => format!("job:{id} writes"),
                };
                write!(f, "{name} is not ejected: {what} on it ({})", at.display())
            }
        }
    }
}
/// Why the volume at a path stays, whatever uses it at the moment. None = it can be ejected.
pub fn stays(app: &App, path: &Path) -> Option<Stays> {
    ejectable(path, &app.engine.files.disks().volumes(), &kept(app)).err()
}
fn kept(app: &App) -> Vec<(Kept, PathBuf)> {
    let mut v = vec![(Kept::Caches, cache_dir()), (Kept::Settings, home_dir())];
    v.extend(app.engine.doc.path().map(|p| (Kept::Project, p)));
    v.extend(app.engine.exporter.writing().into_iter().map(|(id, to)| (Kept::Job(id), PathBuf::from(to))));
    v.extend(std::env::current_exe().ok().map(|p| (Kept::Pounce, p)));
    v
}
/// The volume at `path`, or why it stays.
fn ejectable(path: &Path, all: &[Volume], kept: &[(Kept, PathBuf)]) -> std::result::Result<Volume, Stays> {
    let at = real(path);
    let v = all.iter().find(|x| real(Path::new(&x.path)) == at).ok_or_else(|| Stays::NoVolume(path.to_path_buf()))?;
    if at == Path::new("/") || v.kind == VolumeKind::Internal {
        return Err(Stays::Internal(v.name.clone()));
    }
    match kept.iter().find(|(_, p)| real(p).starts_with(&at)) {
        Some((what, p)) => Err(Stays::Kept { name: v.name.clone(), what: what.clone(), at: p.clone() }),
        None => Ok(v.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Which volumes are ejected, and what is asked of the system. Nothing here touches a disk.
    #[test]
    fn only_spare_volumes_are_ejected() {
        let vol = |path: &str, kind| Volume { path: path.into(), name: path.rsplit('/').next().unwrap().into(), kind, total: 0, free: 0, read_only: false, fs: String::new(), card: None };
        let all = [vol("/", VolumeKind::Internal), vol("/Volumes/PN CARD", VolumeKind::External), vol("/Volumes/PN WORK", VolumeKind::External), vol("/Volumes/PN NAS", VolumeKind::Network), vol("/Volumes/PN INNER", VolumeKind::Internal)];
        let kept = [(Kept::Project, PathBuf::from("/Volumes/PN WORK/film/a.pounce")), (Kept::Job(6), PathBuf::from("/Volumes/PN NAS/out/not/yet/there.mov")), (Kept::Caches, PathBuf::from("/private/tmp"))];
        let why = |p: &str| ejectable(Path::new(p), &all, &kept).err().map(|e| e.to_string()).unwrap_or_default();
        assert_eq!(ejectable(Path::new("/Volumes/PN CARD"), &all, &kept).unwrap().name, "PN CARD");
        assert!(why("/").contains("internal") && why("/Volumes/PN INNER").contains("internal"));
        assert!(why("/Volumes/PN WORK").contains("the project is on it"), "{}", why("/Volumes/PN WORK"));
        assert!(why("/Volumes/PN NAS").contains("job:6 writes on it"));
        // a folder, another name that begins alike, nothing
        assert!(["/Volumes/PN CARD/DCIM", "/Volumes/PN", "/Volumes", ""].iter().all(|p| why(p).contains("not a volume")));
        // the startup disk by the link in /Volumes
        let link = std::env::temp_dir().join(format!("pn-root-{}", std::process::id()));
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink("/", &link).unwrap();
        assert!(why(link.to_str().unwrap()).contains("internal"));
        std::fs::remove_file(link).unwrap();
        // one graceful request for this volume alone
        let asked = std::cell::RefCell::new(vec![]);
        let fake = |done: bool| {
            let asked = &asked;
            move |a: &[&str]| {
                asked.borrow_mut().push(a.join("|"));
                Ok((done, "Volume failed to unmount: in use".to_string()))
            }
        };
        use pn_engine::disks::unmount;
        assert!(unmount(&all[1], &fake(true)).unwrap().0);
        let (gone, says) = unmount(&all[1], &fake(false)).unwrap();
        assert!(!gone && says.contains("in use"));
        assert_eq!(*asked.borrow(), ["unmount|/Volumes/PN CARD", "unmount|/Volumes/PN CARD"], "asked once each time, and never by force");
    }
}
