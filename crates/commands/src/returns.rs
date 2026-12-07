//! Timelines that come back from other programs (xchg-proprietary). Whoever asks for a project that only its own program reads is told what to export there
//! (`pn_engine::natives`); the export that is read then is linked to that project (`Sequence::came`).
use parking_lot::Mutex;
use pn_base::*;
use pn_engine::natives::{Native, Way, native};
use pn_interchange::Format;
use pn_model::came::Came;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Projects that are waited for, at most.
const MOST: usize = 32;
struct Asked {
    path: PathBuf,
    at: SystemTime,
    of: &'static Native,
}
#[derive(Default)]
pub struct Returns(Mutex<Vec<Asked>>);

fn came(project: &Path, of: &Native, file: &Path) -> Came {
    let name = |p: &Path| file_name(&p.to_string_lossy()).to_string();
    Came { project: name(project), program: of.program.into(), file: name(file) }
}
/// That program writes this format.
fn writes(n: &Native, f: Format) -> bool {
    let Way::Timeline(all) = n.way else { return false };
    all.split(", ").any(|x| match x {
        "XML" => f == Format::Xmeml,
        "OpenTimelineIO" => matches!(f, Format::Otio | Format::Otioz | Format::Otiod),
        x => f.id().eq_ignore_ascii_case(x),
    })
}
fn stem(p: &Path) -> String {
    p.file_stem().map(|s| sys::nfc(&s.to_string_lossy()).to_lowercase()).unwrap_or_default()
}
impl Returns {
    /// Somebody asked for this project and was told what to export.
    pub fn asked(&self, path: &Path) {
        let Some(of) = native(path) else { return };
        let mut v = self.0.lock();
        v.retain(|a| a.path != path);
        v.push(Asked { path: path.to_path_buf(), at: SystemTime::now(), of });
        let n = v.len().saturating_sub(MOST);
        v.drain(..n);
    }
    /// The project that a document is the export of: the one that is named; one that was asked for, with the same name or before the document was written; one
    /// with the same name beside it.
    pub fn of(&self, named: Option<&Path>, file: &Path, f: Format) -> Result<Option<Came>> {
        if let Some(p) = named {
            let n = native(p).with_context(|| format!("of is the project of another program, '{}' is none", p.display()))?;
            return Ok(Some(came(p, n, file)));
        }
        let written = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        let v = self.0.lock();
        let fits = |a: &&Asked| writes(a.of, f);
        let same = |a: &&Asked| stem(&a.path) == stem(file);
        let after = |a: &&Asked| written.is_some_and(|t| t >= a.at);
        if let Some(a) = v.iter().rev().filter(fits).find(same).or_else(|| v.iter().rev().filter(fits).find(after)) {
            return Ok(Some(came(&a.path, a.of, file)));
        }
        drop(v);
        let beside = file.parent().and_then(|d| std::fs::read_dir(d).ok());
        let mut all: Vec<PathBuf> = beside.into_iter().flatten().flatten().take(10_000).map(|e| e.path()).filter(|p| stem(p) == stem(file)).collect();
        all.sort();
        Ok(all.iter().find_map(|p| native(p).filter(|n| writes(n, f)).map(|n| came(p, n, file))))
    }
}
