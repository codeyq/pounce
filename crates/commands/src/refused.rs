//! A project file that cannot be opened: what else there is of it.
use crate::versions;
use pn_base::*;
use std::path::Path;

/// Stands behind the reason when there are older states.
pub const WAY_OUT: &str =
    "; older states of it can be opened: project(op=versions, path) lists them, project(op=open, path, version) opens one in its place";

/// The error, and for a file that is there but damaged that it has older states.
pub fn with_way_out(e: AnyError, file: &Path) -> AnyError {
    let said = format!("{e:#}");
    let gone = pn_model::saves::gone(file);
    let e = if gone && !versions::points_at(file).is_empty() {
        anyhow!("{} is not there{WAY_OUT}", file.display())
    } else if damage(&said) && file.is_file() && !versions::points_at(file).is_empty() {
        anyhow!("{said}{WAY_OUT}")
    } else {
        e
    };
    // what somebody has not saved is worth most now
    match pn_model::unsaved::of_file(file).iter().find(|w| w.open.is_none()).filter(|_| gone || file.is_file()) {
        Some(w) => anyhow!("{e:#}; work on it that is in no file is kept: project(op=recover, path={}) opens it", w.file.display()),
        None => e,
    }
}
/// The content of the file is why (not the disk or a newer format).
pub fn damage(e: &str) -> bool {
    !["cannot open ", "project was saved by a newer"].iter().any(|s| e.contains(s))
}
