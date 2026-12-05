//! The folder of a package while it is made. A package has its own name from the beginning (its track files are hours of work and hundreds of gigabytes, which
//! nothing copies); a small file says until the end that it is not finished, so that what a process left which ended in the middle is not taken for a package,
//! and is cleared away by the next one that writes there. It says which Mac and which process makes it: several may write on one server.
use std::io;
use std::path::Path;

const MARK: &str = ".unfinished";

/// What a package is written into, by its name: a kind and an id of its own ("video_….mxf"), and the movie that pictures of ProRes go into first.
fn ours(name: &str) -> bool {
    let stem = name.strip_suffix(".mxf").or(name.strip_suffix(".xml")).unwrap_or_default();
    let id = stem.split_once('_').filter(|(k, _)| ["j2c", "pcm", "sub", "video", "audio", "text", "cpl", "pkl", "opl"].contains(&k.to_lowercase().as_str()));
    id.is_some_and(|(_, id)| id.len() == 36 && crate::Id::parse(id).is_some()) || name == "pictures.mov" || name.starts_with(".pictures.mov.")
}
/// Makes the folder and says that it is not finished. Whether it was made.
pub(crate) fn begin(dir: &Path) -> io::Result<bool> {
    use std::io::Write as _;
    let own = !dir.exists();
    pn_base::ground::folder(dir)?;
    let last = std::fs::read_dir(dir)?.flatten().filter_map(|e| pn_base::output::touched(&e.metadata().ok()?)).max();
    if std::fs::read_to_string(dir.join(MARK)).is_ok_and(|who| pn_base::output::ended(&who, last)) {
        for e in std::fs::read_dir(dir)?.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())) {
            if ours(&e.file_name().to_string_lossy()) || e.file_name() == MARK {
                std::fs::remove_file(e.path())?;
            }
        }
    }
    let full = || {
        let why = format!("{} is not empty: a package is written into a folder of its own", dir.display());
        io::Error::new(io::ErrorKind::AlreadyExists, why)
    };
    if std::fs::read_dir(dir)?.next().is_some() {
        return Err(full());
    }
    // (one of two that come at once makes it)
    let mark = std::fs::File::options().write(true).create_new(true).open(dir.join(MARK));
    mark.map_err(|e| if e.kind() == io::ErrorKind::AlreadyExists { full() } else { e })?.write_all(pn_base::output::maker().as_bytes())?;
    Ok(own)
}
/// The package is whole, or given up.
pub(crate) fn end(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(MARK));
}
pub(crate) fn unfinished(dir: &Path) -> bool {
    dir.join(MARK).exists()
}
